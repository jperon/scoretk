// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/chordlayout.cpp:1536-1643`
// (`ChordLayout::computeUp`, `computeAutoStemDirection`) and
// `stemlayout.cpp:42-160` (`StemLayout::calcDefaultStemLength`) of MuseScore
// Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and others,
// modified (rewritten in Rust) in 2026. Only plain numbers are kept: no
// `EngravingItem` graph, no DOM mutation.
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

//! Compact per-measure atoms, computed once in `Engraver::new`.
//!
//! An atom stores x positions and the numbers needed by page layout; it never
//! borrows the `Score`. This is stage 1 of the plan (§4) with fixed
//! proportional spacing: the real `HorizontalSpacing` springs arrive in P2.

use crate::courtesy::{EndClef, HiddenClef, StartKey, StartTime, Trailer, SMALL_CLEF_MAG};
use alloc::string::String;
use alloc::vec::Vec;

use scoretk_core::model::{
    AccidentalState, AccidentalType, Annotation, Articulation, BarLine, BarLineType, BeamMode,
    BreathType, ChordRestKind, Clef, ClefType, DurationType, FermataType, FiguredBass, Fingering,
    Fraction, GraceType, LyricsSyllabic, MarkerType, Measure, MeasureNumberMode, NoteHeadType,
    Ornament, Placement, RehearsalFrame, RepeatMark, RichText, Score, SegmentItem, SegmentType,
    SpannerNotation, SpannerType, StaffId, StemDirection, StyleSettings, TimeSig, TimeSigType,
    Track, Transpose, TrillCueNote, TupletId, TupletNumberType, UserOffset,
};

use scoretk_smufl::{anchor, glyph, text_width, units_to_fixed};

use crate::accidental_glyph::AccidentalBracket;
use crate::curves::{Curve, CurveEnd, NotePlace};
use crate::hairpins::HairpinAtom;
use crate::header_layout::{self, HeaderStyle, NextElement};
use crate::identity::{NoteIdentity, NoteSourceRange};
use crate::key_naturals::{KeyNaturals, Rule};
use crate::layout::PageSpec;
use crate::lines::LineAtom;
use crate::options::EngraveOptions;
use crate::strokes::Strokes;
use crate::style::{
    LYRIC_WORD_SPACE, MIN_NOTE_DISTANCE, QUARTER_NOTE_SPACE, SP, SYSTEM_HEADER_MIN_START,
};
use crate::written_key::written_fifths;

/// Width of a SMuFL outline in fixed staff spaces (em = 4 sp).
pub(crate) fn glyph_width(name: &str) -> i32 {
    glyph(name)
        .map(|g| units_to_fixed(g.bbox[2] - g.bbox[0]))
        .unwrap_or(1024)
}

/// Width of the first note or rest of a segment, used by
/// `TLayout::layoutFretDiagram` (`tlayout.cpp:2492-2513`) to centre the
/// diagram on the notehead. A grace chord keeps its `graceNoteMag` reduction.
pub(crate) fn placement_head_width(event: &Atom) -> i32 {
    match &event.chord {
        Some(chord) => chord
            .notes
            .first()
            .map_or(glyph_width("noteheadBlack"), |note| {
                glyph_width(note.head)
                    * if chord.grace {
                        crate::grace::GRACE_MAG
                    } else {
                        1024
                    }
                    / 1024
            }),
        None => match event.kind {
            AtomKind::Rest { duration, .. } => glyph_width(rest_name(duration)),
            _ => glyph_width("noteheadBlack"),
        },
    }
}

/// Horizontal centre of a SMuFL glyph relative to its origin, in fixed staff
/// spaces: `bbox.left + bbox.width / 2` (`Rest::centerX`, `rest.cpp:466-471`).
fn glyph_centre(name: &str) -> i32 {
    glyph(name)
        .map(|g| (units_to_fixed(g.bbox[0]) + units_to_fixed(g.bbox[2])) / 2)
        .unwrap_or(SP / 2)
}

/// Local left edge of a chord's shape in `ChordLayout::layoutChords3`
/// (`chordlayout.cpp:2728-2758`): for an up stem the note is shifted so its
/// right edge sits at the nominal head width (`chord->noteHeadWidth()`), for a
/// down stem it stays at the chord origin. Used to convert between the chord
/// origin and our normalized ink-left coordinate.
fn head_shape_left(name: &str, up: bool) -> i32 {
    let nominal = glyph_width("noteheadBlack");
    glyph(name).map_or(0, |g| {
        let left = units_to_fixed(g.bbox[0]);
        let right = units_to_fixed(g.bbox[2]);
        if up {
            // `centreChords` (`chordlayout.cpp:1839-1868`): a head wider
            // than the nominal width is centred, moving its origin by half
            // the excess; a narrower head is only shifted by `noteX`.
            let excess = nominal - right;
            if excess < 0 {
                excess / 2
            } else {
                excess
            }
        } else {
            left
        }
    })
}

/// A note inside a chord atom: position in half-spaces (top line = 0) and
/// the SMuFL head name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteAtom {
    pub line: i32,
    pub head: &'static str,
    pub accidental: Option<&'static str>,
    /// Left and right parenthesis or square bracket around the sign
    /// (`TLayout::layoutAccidental`, `rendering/score/tlayout.cpp:521-618`).
    pub accidental_bracket: AccidentalBracket,
    /// The sign's origin from the chord's x, once stacked with the other
    /// accidentals of the staff at that tick (`crate::accidentals`).
    pub accidental_x: Option<i32>,
    /// Written `(tpc, pitch)`, to redo the accidentals of a moved chord.
    pub spelling: (i8, u8),
    /// Stable MusicXML identity of the source note (or rest).
    pub id: NoteIdentity,
    /// `<visible>0</visible>`: no head nor dots, but the note still sets the
    /// stem and keeps its own accidental (`crate::invisible_items`).
    pub hidden: bool,
    /// `Note::parentheses` (`HAS_PARENTHESES`, `<Symbol>
    /// noteheadParenthesisLeft/Right` or MusicXML `<notehead parentheses>`).
    pub parentheses: bool,
    /// Dot line offset in half-spaces (`Note::setDotRelativeLine`,
    /// `dom/note.cpp:2054-2105`): -1/0/+1 on ordinary notes, ±2 for a unison
    /// inside one chord. Computed once per segment by `crate::dot_position`.
    pub dot_offset: i32,
}

/// A chord with everything the page pass needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChordAtom {
    pub duration: u8,
    pub dots: u8,
    /// A cue/grace chord: smaller stem anchor (`graceNoteMag` 0.7).
    pub grace: bool,
    /// Whether the chord draws the slash of an acciaccatura:
    /// `Chord::showStemSlash()` (`dom/chord.cpp:294`, true for an
    /// `ACCIACCATURA` by default) or the model's `grace_slash`.
    pub slash: bool,
    pub stem_up: bool,
    /// Stem length in 1/1024 staff space, already computed from the C++ rule.
    pub stem_len: i32,
    pub notes: Vec<NoteAtom>,
    /// Head is shared with the opposite-stem voice: do not draw the notehead
    /// or its dots (they are drawn by the other voice).
    pub shared_head: bool,
    /// Laid-out notehead parentheses (`crate::parenthesis`), relative to the
    /// chord origin and staff top.
    pub(crate) note_parens: Vec<crate::parenthesis::NoteParen>,
}

/// One n-olet of an event's tuplet chain, innermost first.
///
/// // Port of `Tuplet` (`engraving/dom/tuplet.h:51-203`) reduced to what the
/// page pass draws: the number (`TupletLayout::createNumber`,
/// `tupletlayout.cpp:151-211`) and the bracket decision (`calcHasBracket`,
/// `dom/tuplet.cpp:206-290`). The pivot model keeps the object; the atom keeps
/// only its display data so a page never borrows the `Score`.
#[derive(Clone, Debug, PartialEq)]
pub struct TupletAtom {
    /// Index in `Score::tuplets`: identity shared by every element.
    pub id: usize,
    /// `Tuplet::ratio()` numerator and denominator as MuseScore keeps them:
    /// the raw `<actualNotes>`/`<normalNotes>` numbers, not reduced
    /// (`dom/tuplet.cpp:590-592`, `types/fraction.h:54-60`: `setNumerator` and
    /// `setDenominator` do not reduce; `dom/tuplet.cpp:626-630`). The number
    /// shows the numerator (`SHOW_NUMBER`) or `numerator:denominator`
    /// (`SHOW_RELATION`), `tupletlayout.cpp:186-188`.
    pub ratio_num: i64,
    pub ratio_den: i64,
    /// `TupletNumberType`: number, ratio or nothing (`dom/tuplet.h:32-35`).
    pub number_type: TupletNumberType,
    /// Explicit bracket request: `Some(has bracket)` only when the source
    /// `bracketType` is not `AUTO_BRACKET` (`dom/tuplet.cpp:206-209`).
    pub bracket: Option<bool>,
    /// Explicit `<direction>` (`DirectionV::AUTO` when `None`),
    /// `tupletlayout.cpp:213-218`.
    pub placement: Option<Placement>,
    /// Manual bracket start/end offsets (`<p1>`/`<p2>`, `tupletlayout.cpp:533-534`).
    pub user_p1: UserOffset,
    pub user_p2: UserOffset,
    /// Automatic placement (`<autoplace>`, `Pid::AUTOPLACE`), true by default.
    pub autoplace: bool,
    /// `TDuration::hooks()` of the tuplet's total duration, used by
    /// `Beam::calcBeamBreaks` for beam-embedded tuplets (`beam.cpp:268-279`).
    pub hooks: u8,
    /// First/last element of the tuplet in the engraved staff, set by
    /// [`mark_tuplet_extents`]. A page-local group missing either mark
    /// crosses a system break and is not drawn (see `tuplet.rs`).
    pub first: bool,
    pub last: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtomKind {
    Clef {
        name: &'static str,
        /// Clef type in force, selecting the staff line of the glyph origin
        /// (`tlayout.cpp:1694-1724`, `ClefInfo::line`).
        clef: ClefType,
        /// A clef change, drawn at `smallClefMag`.
        small: bool,
    },
    KeySig {
        fifths: i8,
        /// Previous key, used to draw cancellation naturals
        /// (`measurelayout.cpp:2597-2660`, `keysig.cpp`).
        prev_fifths: i8,
        /// Cancellation naturals resolved from the style
        /// (`tlayout.cpp:3503-3606`).
        naturals: KeyNaturals,
        /// Clef in force at this key signature: `TLayout::layout(KeySig*)`
        /// reads its fourteen accidental lines from this type
        /// (`tlayout.cpp:3443`, `ClefInfo::lines`).
        clef: ClefType,
    },
    TimeSig {
        numerator: u8,
        denominator: u8,
        /// Display type: C and cut C replace the digits.
        time_type: TimeSigType,
    },
    Chord,
    Rest {
        duration: u8,
        dots: u8,
        /// The source duration is `DurationType::Measure` (a full-measure
        /// rest), which MuseScore centres in the measure
        /// (`measurelayout.cpp:1501-1512`). A plain whole rest is not.
        measure: bool,
    },
    /// One-measure repeat sign (`MeasureRepeat`, `tlayout.cpp:3846-3903`):
    /// a synthetic measure rest replaced by `repeat1Bar` and centred like a
    /// full-measure rest (`measurelayout.cpp:1473-1479, 1501-1514`).
    MeasureRepeat,
}

/// One syllable attached to a chord/rest (`LyricsLayout::layout`,
/// `lyricslayout.cpp:45-170`). The syllable carries its verse, its syllabic
/// state (for hyphens) and whether it starts a melisma extender line
/// (`lyrics.cpp:120-170`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LyricAtom {
    pub verse: usize,
    pub text: String,
    /// `\set stanza` label carried by the source, on the first syllable only.
    pub stanza: Option<String>,
    pub syllabic: LyricsSyllabic,
    pub melisma: bool,
    /// Placement des paroles par rapport à la portée (`Lyrics::placement`).
    pub placement: Placement,
    /// Last chord/rest a melisma spans, from `Lyrics::endTick()`
    /// (`lyricslayout.cpp:135-160`); `None` for a melisma with no resolved
    /// end, which then reaches the system's right edge.
    pub melisma_end: Option<MelismaEnd>,
}

/// Where a melisma extender line ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MelismaEnd {
    /// Last spanned chord/rest, as `(measure ordinal, segment index)`.
    Segment(usize, u16),
    /// `Lyrics::TEMP_MELISMA_TICKS` (`dom/lyrics.h:49`): a one-chord
    /// melisma, whose line is forced to `lyricsMelismaMinLength` when
    /// shorter (`lyricslayout.cpp:243-251`).
    Temp(usize, u16),
}

/// Which display-list class a repeat mark belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepeatClass {
    /// Segno/coda symbol or a text marker (`Fine`, `To Coda`…).
    Marker,
    /// Jump text (`D.S.`, `D.C.`, `D.S. al Fine`…).
    Jump,
}

/// One repeat mark reduced to what the page pass draws.
///
/// // Port of `Marker::symbolString()` (`dom/marker.cpp:245-265`) and the
/// `repeatLeft`/`repeatRight` text styles (`style/textstyle.cpp:819-869`):
/// a symbol marker is centred on its measure start (or end), a text marker
/// or jump is left/right aligned on that same anchor. Text markers and jumps
/// use the 4.7.4 defaults, which are plain Edwin at 10 pt; symbol markers use
/// the 18 pt musical-symbol size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepeatMarkAtom {
    /// Display-list class, `Marker` or `Jump`.
    pub class: RepeatClass,
    /// SMuFL glyph name for a symbol marker (segno, coda…).
    pub glyph: Option<&'static str>,
    /// Text to draw when `glyph` is `None`.
    pub text: String,
    /// Draw at the measure's end bar line instead of its start.
    pub at_end: bool,
    /// Segment index of a mark anchored inside its measure (a `\repeat segno`
    /// whose body starts mid-measure), `None` for the usual bar-line anchor.
    pub segment: Option<u16>,
    /// `Placement::Above` (the 4.7.4 default) or `Below`.
    pub placement: Placement,
}

impl RepeatMarkAtom {
    /// Reduces a pivot-model mark to the drawn form; an invisible mark draws
    /// nothing, as `ExportMusicXml::canWrite` omits its direction.
    fn from_model(mark: &RepeatMark) -> Option<Self> {
        match mark {
            RepeatMark::Marker(value) => {
                if !value.visible {
                    return None;
                }
                // `Marker::symbolString()` recognises only the textual
                // `<sym>…</sym>` tokens; the pivot model already resolved the
                // marker type, so the same symbols are selected from it.
                let glyph = match value.kind {
                    MarkerType::Segno => Some("segno"),
                    MarkerType::VarSegno => Some("segnoSerpent1"),
                    MarkerType::Coda => Some("coda"),
                    MarkerType::VarCoda | MarkerType::Codetta => Some("codaSquare"),
                    MarkerType::ToCodaSym => Some("coda"),
                    MarkerType::Fine
                    | MarkerType::ToCoda
                    | MarkerType::DaCoda
                    | MarkerType::DaDoubleCoda
                    | MarkerType::User => None,
                };
                let text = if glyph.is_some() {
                    String::new()
                } else {
                    marker_text(value.kind, &value.text)
                };
                Some(Self {
                    class: RepeatClass::Marker,
                    glyph,
                    text,
                    at_end: value.kind.is_stop_marker(),
                    segment: None,
                    placement: value.placement,
                })
            }
            RepeatMark::Jump(value) => value.visible.then(|| Self {
                class: RepeatClass::Jump,
                glyph: None,
                text: value.text.clone(),
                at_end: true,
                segment: None,
                placement: value.placement,
            }),
        }
    }

    /// True when the atom draws nothing (an invisible or empty mark).
    pub fn is_empty(&self) -> bool {
        self.glyph.is_none() && self.text.is_empty()
    }
}

/// Fallback label for a marker whose `.mscx`/MusicXML text is empty.
fn marker_text(kind: MarkerType, text: &str) -> String {
    if !text.is_empty() {
        return String::from(text);
    }
    let fallback = match kind {
        MarkerType::Fine => "Fine",
        MarkerType::ToCoda => "To Coda",
        MarkerType::DaCoda => "Da Coda",
        MarkerType::DaDoubleCoda => "Da Doppia Coda",
        MarkerType::ToCodaSym => "To Coda",
        _ => "",
    };
    String::from(fallback)
}

/// MuseScore text style of a free `<words>` direction: the three styles
/// differ only by their point size (all spatium-dependent).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FreeTextStyle {
    /// `staffTextFontSize` 10 pt (`styledef.cpp:1311`).
    Staff,
    /// `expressionFontSize`, 10 pt by default (`styledef.cpp:1129`).
    Expression,
    /// `systemTextFontSize` 10 pt (`styledef.cpp:1291`).
    System,
}

impl FreeTextStyle {
    /// Point size of the MuseScore text style, spatium-dependent in every case.
    pub(crate) fn font_size(self, spec: &PageSpec) -> f64 {
        match self {
            Self::Staff => crate::style::STAFF_TEXT_FONT_SIZE,
            Self::Expression => spec.expression_font_size,
            Self::System => crate::style::SYSTEM_TEXT_FONT_SIZE,
        }
    }
}

/// A direction attached to a segment, reduced to what the page pass draws.
///
/// // Port of `TLayout::layoutDynamic` (`tlayout.cpp:3505-3513`) and
/// `DynamicsLayout::doLayoutDynamic` (`dynamicslayout.cpp:48-97`): a dynamic
/// is a SMuFL glyph centred on the notehead, with the voice's placement.
/// The other families are added by their own steps; all share the segment
/// anchor, so one tick has one x for every direction as for every note
/// (`horizontalspacing.cpp:262-327`).
#[derive(Clone, Debug, PartialEq)]
pub enum DirectionKind {
    /// A `<dynamics>` direction: a simple SMuFL glyph, or custom text markup.
    Dynamic {
        glyph: Option<&'static str>,
        /// Custom text markup drawn by [`crate::dynamic_text`].
        markup: Option<String>,
        /// MuseScore dynamic type tag for optical centring and reference text.
        subtype: Option<String>,
    },
    /// Text of a `<metronome>` or tempo `<words>` direction, with MuseScore's
    /// `<sym>…</sym>` markup and the SMuFL private-use note symbol preserved.
    Tempo { text: String },
    /// SMuFL glyph name of a `<breath-mark>` / caesura direction.
    Breath { glyph: &'static str },
    /// Point d'orgue (`Annotation::Fermata`), centred on the chord or rest of
    /// its segment (`TLayout::layoutFermata`, `tlayout.cpp:1890-1950`).
    Fermata {
        glyph: &'static str,
        anchor: FermataAnchor,
    },
    /// Figured bass (`Annotation::FiguredBass`), drawn as MScoreBC glyphs.
    /// The second field is the tick of its segment in the measure.
    FiguredBass(FiguredBass, i32),
    /// Free `<words>` text: a `StaffText`, `Expression` or `SystemText`
    /// annotation (`direction.rs:496-517` of the MusicXML reader), with the
    /// MuseScore style that sets its point size (10, 11 or 10 pt,
    /// `styledef.cpp:1313,1131,1293`), all spatium-dependent. The
    /// fragments carry their own size and faces when they override the style.
    StaffText {
        text: RichText,
        style: FreeTextStyle,
        /// Base italic of the annotation style (the fragments already carry
        /// their own `<i>`/`</i>` state).
        italic: bool,
        /// `Expression::snapToDynamics`: whether the expression joins the
        /// dynamic's vertical snapping chain (`dom/expression.cpp:160`).
        snap_to_dynamics: bool,
    },
    /// Instrument-change marking (`Annotation::InstrumentChange`,
    /// `InstrumentChange` in `dom/instrchange.h`): a free left/baseline text
    /// in the instrument-change style (`styledef.cpp:1613-1631`).
    InstrumentChange {
        text: RichText,
        /// Size of the style; the fragments override it.
        size_pt: f64,
    },
    /// Chord symbol (`Annotation::Harmony`), drawn above the staff in the
    /// 12 pt chord-symbol font (`styledef.cpp:1106,1110`). `grid` marks a
    /// LilyPond `ChordNames` line: those labels share one baseline instead
    /// of repelling each other vertically, and `chord_changes` repeats the
    /// last label at the start of every system.
    Harmony {
        text: String,
        grid: bool,
        chord_changes: bool,
    },
    /// Fretboard diagram (`Annotation::Harmony::fret_diagram`) with its
    /// optional chord symbol above it (`TLayout::layoutFretDiagram`,
    /// `tlayout.cpp:2399-2527`).
    FretDiagram {
        diagram: scoretk_core::model::FretDiagram,
        text: String,
    },
    /// Rehearsal mark (`Annotation::RehearsalMark`), 14 pt bold and centred
    /// (`styledef.cpp:1363,1366-1368`).
    RehearsalMark { text: String, frame: RehearsalFrame },
}

/// Horizontal anchor of a point d'orgue, relative to its segment x.
///
/// // Port of the x part of `TLayout::layoutFermata` (`tlayout.cpp:1905-1924`):
/// the symbol is centred on the chord (`ChordLayout::centerX`) or the rest
/// (`Rest::centerX`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FermataAnchor {
    /// Centre of the notehead or rest glyph, in fixed staff spaces from the
    /// segment x.
    Offset(i32),
    /// A full-measure rest is centred between the measure header and the
    /// measure end (`measurelayout.cpp:1479-1482, :1501-1514`): its offset is
    /// only known once the measure is laid out.
    MeasureRest,
}

/// One direction of a measure atom.
#[derive(Clone, Debug, PartialEq)]
pub struct DirectionAtom {
    pub kind: DirectionKind,
    /// x offset from the beginning of the measure, in fixed staff spaces.
    pub x: i32,
    /// Index of the source segment, the shared horizontal alignment key.
    pub segment: u16,
    /// Tick of the source segment from the measure start, in 1/1920 of a
    /// whole note (`Segment::rtick()`); `0` is the measure start used by
    /// `TLayout::layoutRehearsalMark`.
    pub tick: i32,
    /// Vertical placement, from the annotation or the style default.
    pub placement: Placement,
    /// Index of the source measure.
    pub measure: usize,
    /// User offset from the `.mscx` (`<offset x="…" y="…"/>`), in fixed units
    /// of a staff space: `x` to the right, `y` down. For a text direction it
    /// replaces the style's `<style>PosAbove/Below</style>` value (not adds to
    /// it) and is part of the shape measured by autoplace
    /// (`dom/textbase.cpp:2970`, `autoplace.cpp:76-120`).
    pub offset: Option<(i32, i32)>,
    /// Position inside a chord/rest span when the annotation hangs on a
    /// `TimeTick` segment (`MeasureLayout::layoutTimeTickAnchors`,
    /// `measurelayout.cpp:3038-3082`).
    pub time: Option<crate::timetick::Anchor>,
}

/// Converts a model offset in staff spaces to fixed units of a staff space.
fn direction_offset(offset: Option<UserOffset>) -> Option<(i32, i32)> {
    offset.map(|offset| {
        (
            (offset.x * f64::from(SP)).round() as i32,
            (offset.y * f64::from(SP)).round() as i32,
        )
    })
}

/// SMuFL glyph of a dynamic text. // Port of the `DYNAMIC_TYPES` table
/// (`engraving/types/typesconv.cpp:1359-1416`), which maps a dynamic's text to
/// the same glyph MuseScore renders through `drawTextBase`
/// (`tdraw.cpp:1216-1219`).
pub(crate) fn dynamic_glyph(text: &str) -> Option<&'static str> {
    Some(match text {
        "pppppp" => "dynamicPPPPPP",
        "ppppp" => "dynamicPPPPP",
        "pppp" => "dynamicPPPP",
        "ppp" => "dynamicPPP",
        "pp" => "dynamicPP",
        "p" => "dynamicPiano",
        "mp" => "dynamicMP",
        "mf" => "dynamicMF",
        "f" => "dynamicForte",
        "ff" => "dynamicFF",
        "fff" => "dynamicFFF",
        "ffff" => "dynamicFFFF",
        "fffff" => "dynamicFFFFF",
        "ffffff" => "dynamicFFFFFF",
        "fp" => "dynamicFortePiano",
        "sf" => "dynamicSforzando1",
        "sfz" => "dynamicSforzato",
        "sffz" => "dynamicSforzatoFF",
        "rfz" => "dynamicRinforzando1",
        "rf" => "dynamicRinforzando",
        "fz" => "dynamicForzando",
        "m" => "dynamicMezzo",
        "r" => "dynamicRinforzando",
        "s" => "dynamicSforzando",
        "z" => "dynamicZ",
        _ => return None,
    })
}

/// SMuFL symbol of a breath/caesura. // Port of `Breath::BREATH_LIST`
/// (`engraving/dom/breath.cpp:39-50`): the `isCaesura` flag selects the
/// centred placement in `TLayout::layoutBreath` (`tlayout.cpp:1485-1491`).
/// Leland ships `breathMarkComma`, `caesura`, `caesuraCurved`, `caesuraShort`
/// and `caesuraSingleStroke`; `breathMarkTick`, `breathMarkSalzedo`,
/// `breathMarkUpbow` and `caesuraThick` come from the Bravura fallback
/// (`scripts/gen-smufl-subset.py`, `BRAVURA_GLYPHS`). `chantCaesura` has no
/// variant in the model: the readers map it to `CaesuraSingle`.
fn breath_glyph(kind: BreathType) -> &'static str {
    match kind {
        BreathType::Comma => "breathMarkComma",
        BreathType::Caesura => "caesura",
        BreathType::CaesuraCurved => "caesuraCurved",
        BreathType::CaesuraShort => "caesuraShort",
        BreathType::CaesuraThick => "caesuraThick",
        BreathType::CaesuraSingle => "caesuraSingleStroke",
        BreathType::Tick => "breathMarkTick",
        BreathType::Upbow => "breathMarkUpbow",
        BreathType::Salzedo => "breathMarkSalzedo",
    }
}

/// SMuFL glyph of a point d'orgue. `Fermata::subtype()` keeps the `Above`
/// name and `TLayout::layoutFermata` (`tlayout.cpp:1926-1936`) flips it to
/// `Below` when the placement is below; the curlew sign has no side.
/// Source: `engraving/dom/fermata.cpp` and `types/symnames.cpp`.
fn fermata_glyph(kind: FermataType, placement: Placement) -> &'static str {
    let above = placement == Placement::Above;
    match (kind, above) {
        (FermataType::Normal, true) => "fermataAbove",
        (FermataType::Normal, false) => "fermataBelow",
        (FermataType::Short, true) => "fermataShortAbove",
        (FermataType::Short, false) => "fermataShortBelow",
        (FermataType::Long, true) => "fermataLongAbove",
        (FermataType::Long, false) => "fermataLongBelow",
        (FermataType::VeryShort, true) => "fermataVeryShortAbove",
        (FermataType::VeryShort, false) => "fermataVeryShortBelow",
        (FermataType::VeryLong, true) => "fermataVeryLongAbove",
        (FermataType::VeryLong, false) => "fermataVeryLongBelow",
        (FermataType::LongHenze, true) => "fermataLongHenzeAbove",
        (FermataType::LongHenze, false) => "fermataLongHenzeBelow",
        (FermataType::ShortHenze, true) => "fermataShortHenzeAbove",
        (FermataType::ShortHenze, false) => "fermataShortHenzeBelow",
        (FermataType::Curlew, _) => "curlewSign",
    }
}

/// One event of a measure atom.
#[derive(Clone, Debug, PartialEq)]
pub struct Atom {
    /// x offset from the beginning of the measure, in fixed staff spaces.
    pub x: i32,
    pub kind: AtomKind,
    pub chord: Option<ChordAtom>,
    /// Voice (track) the event belongs to: even tracks stem up, odd tracks
    /// stem down (`chordlayout.cpp:1584-1588`).
    pub voice: u32,
    /// Source measure number, so beam groups do not silently cross a
    /// measure boundary (`beamlayout.cpp:660-700`).
    pub measure: usize,
    /// Number of beam strokes carried by this chord/rest: `beams()` in
    /// `engraving/dom/chordrest.cpp`, i.e. `duration - quarter`.
    pub beams: u8,
    /// Absolute tick of this event in its measure, in 1/480 quarters. Used by
    /// `BeamLayout::calcIsBeamletBefore` (`beamlayout.cpp:1123-1141`) to tell
    /// whether a lone beam ends a beat subdivision.
    pub tick: i32,
    /// Duration of this event in the same ticks (`ChordRest::ticks()`), for
    /// the subdivision test above.
    pub ticks: i32,
    /// `ChordRest::staffMove()`: the staff the chord is drawn on, relative
    /// to its own.
    pub staff_move: i8,
    /// Vertical offset to the staff a moved chord is drawn on, in the units
    /// of its own staff; set per system by the page pass (`cross_staff.rs`).
    pub dy: i32,
    /// `BeamMode` of the event, used to group beamed chords
    /// (`beamlayout.cpp:622-809`, `beamNoContinue`/`beamModeMid`).
    pub beam_mode: BeamMode,
    /// The source beam mode was explicit (not `Auto`): only an explicit
    /// continuation mode may keep a beam across a barline
    /// (`BeamLayout::createBeams`, `beamlayout.cpp:660-748`).
    pub beam_explicit: bool,
    /// A `<Beam>` element attached to this event starts a new group.
    pub beam_start: bool,
    /// Explicit beam direction from `<Beam><StemDirection>`, if any.
    pub beam_dir: Option<StemDirection>,
    /// True for a cue/grace chord: smaller glyphs and stems
    /// (`beamlayout.cpp:135-340`).
    pub grace: bool,
    /// Index of the source segment in its measure: this is the shared
    /// horizontal alignment key between staves of a system, as `Segment*`
    /// positions are shared by all staves in MuseScore
    /// (`horizontalspacing.cpp:47-89`, `:262-327`).
    pub segment: u16,
    /// Lyrics syllables attached to this chord/rest (`LyricsLayout::layout`,
    /// `lyricslayout.cpp:45-170`); one entry per verse.
    pub lyrics: Vec<LyricAtom>,
    /// Stable identity of a rest, or of the first note of a chord. Used for
    /// note-level items that are not attached to one particular notehead
    /// (stems, flags and lyric syllables).
    pub id: NoteIdentity,
    /// N-olet chain of this event, innermost first (empty outside a n-olet).
    /// The innermost entry is `ChordRest::tuplet`; the following ones are its
    /// parent n-olets (`DurationElement::tuplet()`, `dom/durationelement.h:52,76`).
    pub tuplets: Vec<TupletAtom>,
    /// Explicit `<StemDirection>` of this chord (`Chord::stemDirection()`),
    /// `None` when AUTO. `TupletLayout::computeDirection` weighs an explicit
    /// chord ±1000 against an automatic ±1 (`tupletlayout.cpp:220-230`).
    pub stem_dir: Option<StemDirection>,
    /// Articulations of the chord (`Chord::articulations()`), in file order.
    pub articulations: Vec<Articulation>,
    /// Ornaments of the chord, which join the articulations' stack.
    pub ornaments: Vec<Ornament>,
    /// Drawn fingerings of the chord's notes, each with the rank of its note
    /// in [`ChordAtom::notes`].
    pub fingerings: Vec<(usize, Fingering)>,
    /// Visible arpeggio of the chord (`crate::arpeggios`).
    pub arpeggio: Option<scoretk_core::model::ArpeggioType>,
    /// Chord line of the chord (`crate::chord_lines`): fall, doit, plop or
    /// scoop (`Chord::chord_line`). The model stores it on the chord because
    /// the anchor note is lost.
    pub chord_line: Option<scoretk_core::model::ChordLineType>,
    /// Tremolo of the chord and whether it joins two chords
    /// (`crate::tremolos`).
    pub tremolo: crate::tremolos::Sign,
    /// Small cue note of a trill starting on this chord (`crate::trill_cue_note`).
    pub trill_cue: Option<crate::trill_cue_note::TrillCueAtom>,
}

impl Default for Atom {
    fn default() -> Self {
        Self::simple(
            0,
            AtomKind::Rest {
                duration: 4,
                dots: 0,
                measure: false,
            },
        )
    }
}

impl Default for MeasureAtom {
    fn default() -> Self {
        Self {
            number: 0,
            numbering: 0,
            exclude_from_numbering: false,
            measure_number_mode: MeasureNumberMode::Auto,
            ordinal: 0,
            width: 0,
            spring: 0,
            events: Vec::new(),
            start_bar: BarCode(0),
            begin_bar: BarCode(0),
            end_bar: BarCode(0),
            start_bar_span: crate::barline_types::BarSpan::FULL,
            end_bar_span: crate::barline_types::BarSpan::FULL,
            bar_style: Default::default(),
            line_break: false,
            page_break: false,
            section_break: false,
            frame_before: 0,
            frame_header: false,
            frame_after: 0,
            frame_lead: 0,
            clef_name: "gClef",
            clef: ClefType::G,
            key_fifths: 0,
            start_key: None,
            start_repeat_chord_x: None,
            start_time: None,
            trailer: None,
            end_clef: None,
            hidden_clef: None,
            header_naturals: None,
            header_naturals_plan: KeyNaturals::NONE,
            mm_rest_count: 1,
            mm_rest_one: false,
            segment_bases: Vec::new(),
            segment_minima: Vec::new(),
            segment_stretch: Vec::new(),
            segment_text_minima: Vec::new(),
            timing: crate::timetick::SegmentTiming::default(),
            header_width: 0,
            min_measure: None,
            repeat_marks: Vec::new(),
            directions: Vec::new(),
            mid_bars: Vec::new(),
            curves: Vec::new(),
            hairpins: Vec::new(),
            lines: Vec::new(),
            voltas: Vec::new(),
            text_lines: Vec::new(),
            glissandos: Vec::new(),
        }
    }
}

impl Atom {
    pub(crate) fn simple(x: i32, kind: AtomKind) -> Self {
        Self::at_segment(x, kind, 0)
    }

    pub(crate) fn at_segment(x: i32, kind: AtomKind, segment: u16) -> Self {
        Self {
            x,
            kind,
            chord: None,
            voice: 0,
            measure: 0,
            beams: 0,
            tick: 0,
            ticks: 0,
            staff_move: 0,
            dy: 0,
            beam_mode: BeamMode::Auto,
            beam_explicit: false,
            beam_start: false,
            beam_dir: None,
            grace: false,
            segment,
            lyrics: Vec::new(),
            id: NoteIdentity::default(),
            tuplets: Vec::new(),
            stem_dir: None,
            articulations: Vec::new(),
            ornaments: Vec::new(),
            fingerings: Vec::new(),
            arpeggio: None,
            chord_line: None,
            tremolo: None,
            trill_cue: None,
        }
    }
}

/// Bar-line code: 0 none, 1 single, 2 double, 3 final, 4 start repeat,
/// 5 end repeat, 6 end-start repeat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarCode(pub u8);

/// One measure, reduced to numbers and glyph names.
#[derive(Clone, Debug, PartialEq)]
pub struct MeasureAtom {
    pub number: usize,
    /// Measure number as MuseScore counts it (0-based, `Measure::no()`):
    /// `MeasureLayout::adjustMeasureNo` (`measurelayout.cpp:1189-1203`) adds
    /// `Measure::noOffset()`, consumes a number unless the measure is
    /// irregular, and restarts at 0 after a section break with
    /// `startWithMeasureOne`. It can go backwards or be negative with a
    /// negative offset; the MMRest range writes `no()+1 – no()+count`
    /// (`measurelayout.cpp:1361-1370`).
    pub numbering: i32,
    /// // Port of `Measure::showsMeasureNumber` / `Measure::irregular()`
    /// (`measure.cpp`, `measurelayout.cpp:1327`): an irregular measure
    /// (actual length != nominal, `<irregular>1</irregular>`) is excluded
    /// from numbering and must not display a number; the system-start
    /// number belongs to the first *numbered* measure of the system.
    pub exclude_from_numbering: bool,
    /// Per-measure number mode (`<measureNumberMode>`): AUTO, SHOW or HIDE
    /// (`Measure::measureNumberMode`, `dom/measure.cpp:615-625`).
    pub measure_number_mode: MeasureNumberMode,
    /// Index in `Score::measures` (0-based), the time map's `ordinal`. Unlike
    /// `number` it is unaffected by displayed-number offsets and section
    /// numbering resets.
    pub ordinal: usize,
    /// Minimum width from the natural spring lengths of `HorizontalSpacing`.
    pub width: i32,
    /// Sum of the segments' duration stretches (1/1024); each segment's
    /// spring constant is `1 / stretch` (`horizontalspacing.cpp:204`).
    pub spring: i32,
    pub events: Vec<Atom>,
    pub start_bar: BarCode,
    /// Explicit `SegmentType::BeginBarLine` bar line of the measure, if any
    /// (`read_bar_line` `read4xx`/`read302`, `measurelayout.cpp:2843-2884`).
    pub begin_bar: BarCode,
    pub end_bar: BarCode,
    /// Vertical extent of the start/end bar line (`tlayout.cpp:1060-1062`).
    pub start_bar_span: crate::barline_types::BarSpan,
    pub end_bar_span: crate::barline_types::BarSpan,
    /// Bar line dimensions of the score style.
    pub bar_style: crate::bar_style::BarStyle,
    /// A `<LayoutBreak>` line ends the system after this measure.
    pub line_break: bool,
    /// A `<LayoutBreak>` page ends the page after this measure (and implies
    /// `line_break`).
    pub page_break: bool,
    /// A `<LayoutBreak>` section ends the system after this measure and opens
    /// a new section (`layoutbreak.cpp`: the break belongs to the measure
    /// before; the model stores it as `section_break_before` on the next
    /// measure). // Port of `MeasureBase::sectionBreak()`
    /// (`systemlayout.cpp:113,252`), copied onto an MMRest from its last
    /// underlying measure (`measurelayout.cpp:277`).
    pub section_break: bool,
    /// Room of the breakless horizontal frames standing before this measure.
    pub frame_before: i32,
    /// Those frames ask for a clef and key again (`createSystemHeader`).
    pub frame_header: bool,
    /// Room of the horizontal frames closing the system after this measure.
    pub frame_after: i32,
    /// Set by the breaking pass: room left free before this measure in its
    /// system.
    pub frame_lead: i32,
    /// Clef in force at this measure, repeated as a system header when the
    /// measure opens a system (`measurelayout.cpp:2530-2590`, `genClef`).
    pub clef_name: &'static str,
    /// Clef type paired with `clef_name`; the generated system header needs
    /// it for the glyph's staff line and for the key signature's 14 lines
    /// (`tlayout.cpp:1696`, `:3443`).
    pub clef: ClefType,
    /// Key signature in force at this measure, repeated as a system header
    /// when non-C (`measurelayout.cpp:2597-2660`, `genKeysig`).
    pub key_fifths: i8,
    /// Number of source measures folded into a multi-measure rest (1 when
    /// this is an ordinary measure). // Port of `Measure::isMMRest` and
    /// `MeasureLayout::layoutMeasure`'s centring step (`:1486-1491`).
    pub mm_rest_count: u16,
    /// True when this atom is a one-measure multi-measure rest
    /// (`<multiMeasureRest>1</multiMeasureRest>` or a single measure deduced
    /// by `createMultiMeasureRests`), as opposed to an ordinary measure:
    /// `mm_rest_count` is 1 in both cases. // Port of `Measure::isMMRest`
    /// (`dom/measure.h:314`) and `MeasureLayout::createMultiMeasureRestsIfNeed`
    /// (`measurelayout.cpp:855-901`).
    pub mm_rest_one: bool,
    /// Cursor x at the beginning of each source segment, indexed by segment
    /// number. Shared between staves by `align_staves` so a tick has one x
    /// for the whole system (`horizontalspacing.cpp:262-327`). The gap to the
    /// next segment is the **maximum** of the note shapes' width and the
    /// lyrics' demand (`horizontalspacing.cpp:1216-1266`): both are one and
    /// the same width, never two widths that get added together.
    pub segment_bases: Vec<i32>,
    /// Incompressible demand of each segment span, indexed like
    /// `segment_bases`: the note-collision and lyric distances
    /// (`minHorizontalDistance`, `horizontalspacing.cpp:1216-1266`) the span
    /// had to satisfy when it was built. The rest of the span is duration
    /// spring, which a squeezed system may reduce; a span is never reduced
    /// below this value. Zero for a span with no recorded demand.
    pub segment_minima: Vec<i32>,
    /// Duration stretch of each segment (`Segment::stretch`,
    /// `horizontalspacing.cpp:730-738`), parallel to `segment_bases`: the
    /// spring of `justifySystem` (`:185-212`). Zero where unknown.
    pub segment_stretch: Vec<i32>,
    /// The part of `segment_minima` that comes from text: lyric and
    /// chord-symbol distances. The second compression level of an overfull
    /// system (`SystemPlan::min_scale`) may shrink the note demand but never
    /// this one, so two syllables or two chord names can never touch.
    pub segment_text_minima: Vec<i32>,
    /// Timing of segments anchored at an instant without a chord/rest
    /// (`crate::timetick`); empty for an ordinary measure.
    pub timing: crate::timetick::SegmentTiming,
    /// Width of the clef/key header generated at a system start.
    pub header_width: i32,
    /// Inputs of `HorizontalSpacing::computeMinMeasureWidth`
    /// (`horizontalspacing.cpp:1012-1046`); `None` on hand-built atoms.
    pub min_measure: Option<crate::min_measure_width::MinMeasureInfo>,
    /// Key change at the measure start: a system header takes it over (see
    /// `system_header`) and the previous system announces it (`courtesy`).
    pub start_key: Option<StartKey>,
    /// First chord/rest x of a measure that opens with a start repeat when
    /// its explicit key signature at the start is not written: the repeat
    /// bar line and its `barNoteDistance` stay reserved
    /// (`measurelayout.cpp:1102-1117`, `paddingtable.cpp:127,131`). Shared by
    /// all staves in `align_staves`; `system_header::drop_start_key` keeps
    /// the following chord at this x instead of removing the repeat room too.
    pub start_repeat_chord_x: Option<i32>,
    /// Time signature change at the measure start.
    pub start_time: Option<StartTime>,
    /// Courtesy signs after the bar line, when this measure ends a system.
    pub trailer: Option<Trailer>,
    /// Clef change at the measure end, drawn before its bar line.
    pub end_clef: Option<EndClef>,
    /// Trailing clef to remove if this measure ends a system.
    pub hidden_clef: Option<HiddenClef>,
    /// Previous key a system header cancels with naturals.
    pub header_naturals: Option<i8>,
    /// Naturals the generated system header draws for that previous key,
    /// resolved with the score's style by `courtesy::prepare`.
    pub header_naturals_plan: KeyNaturals,
    /// Repeat markers and jumps attached to the measure (`Measure::repeat_marks`).
    /// Only the top visible staff carries them: they are system decorations
    /// drawn once per system (`MarkerLayout`/`TDraw::draw(Marker*)`).
    pub repeat_marks: Vec<RepeatMarkAtom>,
    /// Annotations placed at their segment's x: dynamics, tempo, breath,
    /// staff text (`Segment::annotations()` in `engraving/dom/segment.h`).
    pub directions: Vec<DirectionAtom>,
    /// Bar lines placed inside the measure (`SegmentType::BarLine`), as a
    /// source segment index and code. MuseScore draws them at the segment's
    /// x, with the same span as the measure-end bar line
    /// (`MeasureLayout::barLinesSetSpan`, `measurelayout.cpp:1552-1583`).
    pub mid_bars: Vec<(u16, BarCode, crate::barline_types::BarSpan)>,
    /// Ties and slurs spanning this measure, copied to every measure they
    /// cross so a page can draw them without the score.
    pub curves: Vec<Curve>,
    /// Hairpins spanning this measure, like `curves`.
    pub hairpins: Vec<HairpinAtom>,
    /// Ottavas, pedals and trills spanning this measure.
    pub lines: Vec<LineAtom>,
    /// Volta brackets spanning this measure (`crate::volta`).
    pub voltas: Vec<crate::volta::VoltaAtom>,
    /// Text lines spanning this measure (`crate::text_lines`).
    pub text_lines: Vec<crate::text_lines::TextLineAtom>,
    /// Glissandos starting or ending in this measure (`crate::glissandos`).
    pub glissandos: Vec<crate::glissandos::GlissandoAtom>,
}

impl MeasureAtom {
    /// Layout of the clef/key header generated at a system start on this
    /// staff: `(clef_x, key_x, header_right, shift_of_source_events)`.
    ///
    /// // Port of `MeasureLayout::addHeaderClef` / `addHeaderKeySig`
    /// (`measurelayout.cpp:2530-2660`), `HorizontalSpacing::
    /// getFirstSegmentXPos` (`horizontalspacing.cpp:1183-1213`), the padding
    /// table (`paddingtable.cpp:116-160`) and `needsHeaderSpacingExceptions`
    /// (`horizontalspacing.cpp:1346-1362, 1404-1417`).
    fn generated_header(
        &self,
        style: &HeaderStyle,
        begin_bar: bool,
    ) -> (i32, Option<i32>, i32, i32) {
        let clef_x = style.clef_left_margin + if begin_bar { style.bar_width } else { 0 };
        let clef_right = clef_x + header_layout::glyph_width(self.clef_name);
        let has_key = (self.key_fifths != 0 || self.header_naturals.is_some())
            && !self.start_key.is_some_and(|key| key.hidden);
        let key_x = clef_right + style.clef_key_distance;
        let key_right = if has_key {
            key_x
                + style.key_width(
                    self.key_fifths,
                    self.header_naturals.unwrap_or(self.key_fifths),
                    self.header_naturals_plan,
                    self.clef,
                )
        } else {
            clef_right
        };
        let header_right = key_right;
        // A source time signature at the measure start stays after the
        // generated clef/key (`addHeaderKeySig` keeps the tick-0 TimeSig).
        let mut source_time = None;
        for event in &self.events {
            if matches!(
                event.kind,
                AtomKind::Chord | AtomKind::Rest { .. } | AtomKind::MeasureRepeat
            ) {
                break;
            }
            if matches!(event.kind, AtomKind::TimeSig { .. }) && event.segment != u16::MAX {
                source_time = Some(event);
            }
        }
        let first_chord = self.events.iter().find(|event| {
            matches!(
                event.kind,
                AtomKind::Chord | AtomKind::Rest { .. } | AtomKind::MeasureRepeat
            )
        });
        // Left extent of the first chord/rest shape (its accidentals),
        // relative to the chord segment x (`horizontalSpacing.cpp:1330`,
        // `paddingtable.cpp:118,146,153`).
        let mut shape_left = 0;
        let mut has_accidental = false;
        if let Some(first_segment) = first_chord.map(|event| event.segment) {
            for event in &self.events {
                if event.segment != first_segment {
                    continue;
                }
                let Some(chord) = event.chord.as_ref() else {
                    continue;
                };
                for note in &chord.notes {
                    if let Some(x) = note.accidental_x {
                        shape_left = shape_left.min(x);
                        has_accidental = true;
                    }
                }
            }
        }
        let target_right = if source_time.is_some() {
            let gap = if has_key {
                style.key_timesig_distance
            } else {
                style.clef_timesig_distance
            };
            header_right + gap
        } else {
            header_right
                + header_layout::header_to_chord_gap(
                    false,
                    has_key,
                    shape_left,
                    has_accidental,
                    style,
                )
        };
        let source_x = if let Some(time) = source_time {
            time.x
        } else {
            first_chord.map_or(0, |event| event.x)
        };
        let shift = target_right - source_x;
        (clef_x, has_key.then_some(key_x), header_right, shift)
    }

    /// Width the clef/key header generated at a system start adds before the
    /// source content (the shift the source events receive).
    pub(crate) fn system_header_width(&self, style: &HeaderStyle, begin_bar: bool) -> i32 {
        self.generated_header(style, begin_bar).3
    }

    /// Returns a copy preceded by the clef/key header MuseScore generates at
    /// the start of a system. // Port of `measurelayout.cpp:2530-2590` and
    /// `:2597-2660`: `genClef` and `genKeysig` are true by default, so a
    /// clef (and a non-C key) is generated on every system, not only the
    /// first one. The header has fixed width and does not take part in the
    /// spring justification.
    pub(crate) fn with_system_header(&self, style: &HeaderStyle, begin_bar: bool) -> Self {
        let mut atom = self.clone();
        let (clef_x, key_x, _right, header_width) = self.generated_header(style, begin_bar);
        let mut events = Vec::with_capacity(self.events.len() + 2);
        events.push(Atom::simple(
            clef_x,
            AtomKind::Clef {
                name: self.clef_name,
                clef: self.clef,
                small: false,
            },
        ));
        if let Some(key_x) = key_x {
            events.push(Atom::simple(
                key_x,
                AtomKind::KeySig {
                    fifths: self.key_fifths,
                    prev_fifths: self.header_naturals.unwrap_or(self.key_fifths),
                    naturals: self.header_naturals_plan,
                    clef: self.clef,
                },
            ));
        }
        for event in &mut atom.events {
            event.x += header_width;
        }
        for base in &mut atom.segment_bases {
            *base += header_width;
        }
        for direction in &mut atom.directions {
            direction.x += header_width;
        }
        atom.width += header_width;
        atom.header_width = header_width;
        // Header events keep their own absolute style x; they do not move
        // with the aligned chord segments (segment sentinel u16::MAX).
        for event in &mut events {
            event.segment = u16::MAX;
        }
        events.append(&mut atom.events);
        atom.events = events;
        atom
    }
}

/// Diatonic index of a note, with C = 0 in each octave.
fn diatonic(tpc_value: i8, pitch: u8) -> i32 {
    let step = (i32::from(tpc_value) - 13).rem_euclid(7); // F,C,G,D,A,E,B
    let alteration = (i32::from(tpc_value) - 13).div_euclid(7);
    const STEP_PC: [i32; 7] = [5, 0, 7, 2, 9, 4, 11];
    let pc = STEP_PC[step as usize];
    // C,D,E,F,G,A,B order: 0,1,2,3,4,5,6.
    const ORDER: [i32; 7] = [3, 0, 4, 1, 5, 2, 6];
    let order = ORDER[step as usize];
    let octave = (i32::from(pitch) - pc - alteration).div_euclid(12) - 1;
    octave * 7 + order
}

/// Diatonic index of the bottom staff line for a clef, in concert pitch.
///
/// // Port of `engraving/dom/utils.cpp:705-724` (`absStep`/`relStep` use
/// `ClefInfo::pitchOffset(clef)`, the `pOff` column of `clef.cpp:50-91`) and
/// `engraving/dom/clef.cpp:48-92`: `pOff` is the top line's diatonic step in
/// MuseScore's `absStep` numbering (C4 = 35), while our `diatonic` numbers C0
/// as 0 (C4 = 28), and the bottom staff line is 8 half-steps below the top
/// line. Hence `bottom = pOff - 7 - 8 = pOff - 15`. All transposing clefs
/// (`G8vb`, `G15ma`, `F8vb`, `FBaritone`, `FSubbass`, `G1`…) are in that one
/// table; octave changes are therefore already in `pOff`, with no second
/// `octave_change()` correction.
pub(crate) fn bottom_line_note(clef: ClefType) -> i32 {
    crate::clef::pitch_offset(clef) - 15
}

/// Note position in half-space units: top line = 0, bottom line = 8.
pub(crate) fn note_line(tpc_value: i8, pitch: u8, bottom: i32) -> i32 {
    8 - (diatonic(tpc_value, pitch) - bottom)
}

fn clef_name(clef: ClefType) -> &'static str {
    match clef {
        ClefType::G => "gClef",
        ClefType::G8Vb => "gClef8vb",
        ClefType::G8Va => "gClef8va",
        ClefType::G15Mb => "gClef15mb",
        ClefType::G15Ma => "gClef15ma",
        ClefType::G1 => "gClef",
        ClefType::F => "fClef",
        ClefType::F8Vb => "fClef8vb",
        ClefType::F8Va => "fClef8va",
        ClefType::F15Mb => "fClef15mb",
        ClefType::F15Ma => "fClef15ma",
        ClefType::FBaritone | ClefType::FSubbass => "fClef",
        ClefType::C1 | ClefType::C2 | ClefType::C3 | ClefType::C4 | ClefType::C5 => "cClef",
        _ => "gClef",
    }
}

/// SMuFL stem anchor y of a head, in font units, up-positive.
/// // Port of `stemlayout.cpp:60-63, 220-228` (`extraHeight`, `stemPosX`):
/// MuseScore reads `stemUpSE`/`stemDownNW` from the head's metadata.
fn stem_anchor_units(name: &str, up: bool) -> i16 {
    let anchor_name = if up { "stemUpSE" } else { "stemDownNW" };
    glyph(name)
        .and_then(|g| anchor(g, anchor_name))
        .map(|a| a.1)
        .unwrap_or(40)
}

pub(crate) fn accidental_name(kind: AccidentalType) -> Option<&'static str> {
    match kind {
        AccidentalType::Flat => Some("accidentalFlat"),
        AccidentalType::Natural => Some("accidentalNatural"),
        AccidentalType::Sharp => Some("accidentalSharp"),
        AccidentalType::DoubleFlat => Some("accidentalDoubleFlat"),
        AccidentalType::DoubleSharp => Some("accidentalDoubleSharp"),
        AccidentalType::NaturalFlat => Some("accidentalNaturalFlat"),
        AccidentalType::NaturalSharp => Some("accidentalNaturalSharp"),
        AccidentalType::TripleFlat => Some("accidentalTripleFlat"),
        AccidentalType::TripleSharp => Some("accidentalTripleSharp"),
        AccidentalType::None | AccidentalType::Other(_) => None,
    }
}

pub fn duration_code(duration: DurationType) -> u8 {
    match duration {
        DurationType::Long => 0,
        DurationType::Breve => 1,
        DurationType::Whole | DurationType::Measure => 2,
        DurationType::Half => 3,
        DurationType::Quarter => 4,
        DurationType::Eighth => 5,
        DurationType::Sixteenth => 6,
        DurationType::ThirtySecond => 7,
        DurationType::SixtyFourth => 8,
        DurationType::OneHundredTwentyEighth => 9,
        DurationType::TwoHundredFiftySixth => 10,
        DurationType::FiveHundredTwelfth => 11,
        DurationType::OneThousandTwentyFourth => 12,
        DurationType::Zero | DurationType::Invalid => 4,
    }
}

/// Default beam groups of a time signature, ported from `groups.cpp:43-100`
/// (`noteGroups`) and `:313-335` (`Groups::endings`). A node's `pos` is in
/// `Constants::DIVISION / 8` ticks (60 ticks per quarter at DIVISION 480),
/// and `action` holds four nibbles: one beam mode per duration from the
/// eighth to the thirty-second.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct BeamGroups {
    nodes: alloc::vec::Vec<(i32, u16)>,
}

/// Shortest `(duration type, dots)` per beat, keyed by voice
/// (`groups.cpp:175-192`).
type BeatSubdivisions = alloc::vec::Vec<(u32, alloc::vec::Vec<Option<(u8, u8)>>)>;

impl BeamGroups {
    fn from_time_sig(time: &scoretk_core::model::TimeSig) -> Self {
        if let Some(explicit) = &time.groups {
            // MuseScore writes node positions in absolute ticks and divides
            // them by 60 in `Groups::addStop` (`groups.cpp:351-370`).
            let mut nodes: alloc::vec::Vec<_> = explicit
                .iter()
                .map(|&(pos, action)| (if pos >= 60 { pos / 60 } else { pos }, action))
                .collect();
            nodes.sort_by_key(|node| node.0);
            return Self { nodes };
        }
        let n = time.numerator;
        let d = time.denominator;
        let default = match (n, d) {
            (2, 2) => Some(
                &[
                    (4, 0x200),
                    (8, 0x110),
                    (12, 0x200),
                    (16, 0x111),
                    (20, 0x200),
                    (24, 0x110),
                    (28, 0x200),
                ][..],
            ),
            (3, 2) => Some(
                &[
                    (4, 0x200),
                    (8, 0x110),
                    (12, 0x200),
                    (16, 0x111),
                    (20, 0x200),
                    (24, 0x110),
                    (28, 0x200),
                    (32, 0x111),
                    (36, 0x200),
                    (40, 0x110),
                    (44, 0x200),
                ][..],
            ),
            (4, 2) => Some(
                &[
                    (4, 0x200),
                    (8, 0x110),
                    (12, 0x200),
                    (16, 0x111),
                    (20, 0x200),
                    (24, 0x110),
                    (28, 0x200),
                    (32, 0x111),
                    (36, 0x200),
                    (40, 0x110),
                    (44, 0x200),
                    (48, 0x111),
                    (52, 0x200),
                    (56, 0x110),
                    (60, 0x200),
                ][..],
            ),
            (2, 4) => Some(&[(4, 0x200), (8, 0x111), (12, 0x200)][..]),
            (3, 4) => Some(
                &[
                    (4, 0x200),
                    (8, 0x111),
                    (12, 0x200),
                    (16, 0x111),
                    (20, 0x200),
                ][..],
            ),
            (4, 4) => Some(
                &[
                    (4, 0x200),
                    (8, 0x110),
                    (12, 0x200),
                    (16, 0x111),
                    (20, 0x200),
                    (24, 0x110),
                    (28, 0x200),
                ][..],
            ),
            (5, 4) => Some(
                &[
                    (4, 0x200),
                    (8, 0x110),
                    (12, 0x200),
                    (16, 0x110),
                    (20, 0x200),
                    (24, 0x111),
                    (28, 0x200),
                    (32, 0x110),
                    (36, 0x200),
                ][..],
            ),
            (6, 4) => Some(
                &[
                    (4, 0x200),
                    (8, 0x110),
                    (12, 0x200),
                    (16, 0x110),
                    (20, 0x200),
                    (24, 0x111),
                    (28, 0x200),
                    (32, 0x110),
                    (36, 0x200),
                    (40, 0x110),
                    (44, 0x200),
                ][..],
            ),
            (3, 8) => Some(&[(4, 0x200), (8, 0x200)][..]),
            (5, 8) => Some(&[(4, 0x200), (8, 0x200), (12, 0x111), (16, 0x200)][..]),
            (6, 8) => Some(
                &[
                    (4, 0x200),
                    (8, 0x200),
                    (12, 0x111),
                    (16, 0x200),
                    (20, 0x200),
                ][..],
            ),
            (7, 8) => Some(
                &[
                    (4, 0x200),
                    (8, 0x200),
                    (12, 0x111),
                    (16, 0x200),
                    (20, 0x111),
                    (24, 0x200),
                ][..],
            ),
            (9, 8) => Some(
                &[
                    (4, 0x200),
                    (8, 0x200),
                    (12, 0x111),
                    (16, 0x200),
                    (20, 0x200),
                    (24, 0x111),
                    (28, 0x200),
                    (32, 0x200),
                ][..],
            ),
            (12, 8) => Some(
                &[
                    (4, 0x200),
                    (8, 0x200),
                    (12, 0x111),
                    (16, 0x200),
                    (20, 0x200),
                    (24, 0x111),
                    (28, 0x200),
                    (32, 0x200),
                    (36, 0x111),
                    (40, 0x200),
                    (44, 0x200),
                ][..],
            ),
            _ => None,
        };
        if let Some(nodes) = default {
            return Self {
                nodes: nodes.to_vec(),
            };
        }
        // `Groups::endings`: one stop at each beat of an unlisted signature.
        let step = match d {
            2 => 16,
            4 => 8,
            8 => 4,
            16 => 2,
            32 => 1,
            _ => 4,
        };
        let nodes = (1..n.max(1)).map(|i| (step * i, 0x111)).collect();
        Self { nodes }
    }

    /// `Groups::beamMode` (`groups.cpp:266-307`): the action nibble selected
    /// by the chord's duration (eighth, sixteenth, thirty-second or shorter).
    fn beam_mode(&self, tick: i32, duration: u8) -> BeamMode {
        let shift = match duration {
            5 => 0,
            6 => 4,
            _ => 8,
        };
        for &(pos, action) in &self.nodes {
            if pos * 60 < tick {
                continue;
            }
            if pos * 60 > tick {
                break;
            }
            return match (action >> shift) & 0xf {
                1 => BeamMode::Begin,
                2 => BeamMode::Begin16,
                3 => BeamMode::Begin32,
                _ => BeamMode::Auto,
            };
        }
        BeamMode::Auto
    }
}

/// Actual duration in MuseScore ticks (480 per quarter, 1920 per whole),
/// used by `Groups::baseBeamMode` to find the beat subdivision.
pub(crate) fn duration_ticks(duration: u8, dots: u8) -> i32 {
    if duration < 2 {
        return 1920;
    }
    let base = 1920i32 >> (duration - 2).min(10);
    let factor = match dots {
        1 => 3,
        2 => 7,
        _ => 1,
    };
    base * factor / (1 << dots.min(2))
}

/// `TDuration::operator<` (`durationtype.cpp:289-300`): a shorter note value
/// (larger `DurationType` code) sorts before a longer one, and a plain value
/// before a dotted one of the same type. `std::min` in
/// `Groups::actualBeamMode` (`groups.cpp:244`) therefore selects the shortest
/// duration in a beat.
fn shorter_duration(a: (u8, u8), b: (u8, u8)) -> (u8, u8) {
    if a.0 < b.0 || (a.0 == b.0 && b.1 < a.1) {
        b
    } else {
        a
    }
}

/// Port of `Groups::actualBeamMode` (`groups.cpp:233-255`): for a denominator
/// of 4 and a chord on a quarter boundary, recompute the mode with the
/// shortest duration found in the note's own beat. Using the previous beat's
/// subdivision would wrongly break a 16-16-8 group whose 8th starts a beat
/// with no shorter note (`beamlayout.cpp:1123-1141` uses the same beat-local
/// subdivision). `DIVISION` is 480 ticks per quarter (`types/constants.h:105`).
fn subdivision_min(denominator: u8, tick: i32, beats: &[Option<(u8, u8)>]) -> Option<(u8, u8)> {
    if denominator != 4 || tick <= 0 || tick % 480 != 0 {
        return None;
    }
    let beat = (tick / 480) as usize;
    beats.get(beat).copied().flatten()
}

/// Port of `Groups::baseBeamMode` (`groups.cpp:107-162`) and
/// `Groups::actualBeamMode` (`:199-263`): an explicit mode always wins;
/// automatic chords follow the time-signature groups, with a beam starting
/// at tick zero and continuing as `Mid` elsewhere. Rests with an automatic
/// mode are not beamed (`actualBeamMode`, `:215-218`). `min_duration` is the
/// beat subdivision override of `actualBeamMode:233-255`, applied by
/// temporarily replacing `cr->durationType()` (`:249-253`).
fn beam_mode_for(
    explicit: BeamMode,
    is_rest: bool,
    duration: (u8, u8), // duration type and dot count
    tick: i32,
    prev_ticks: i32,
    groups: &BeamGroups,
    min_duration: Option<(u8, u8)>,
) -> BeamMode {
    if !matches!(explicit, BeamMode::Auto) {
        return explicit;
    }
    if is_rest || duration.0 <= 4 {
        return BeamMode::None;
    }
    // `setDurationType(minDuration)` (`groups.cpp:249`) changes both the type
    // used by the group lookup and `cr->ticks()` in the while loop above it.
    let lookup_duration = min_duration.map_or(duration.0, |(duration, _)| duration);
    let own_ticks = min_duration.map_or_else(
        || duration_ticks(duration.0, duration.1),
        |(duration, dots)| duration_ticks(duration, dots),
    );
    let mut beat = 240; // start with an eighth (`groups.cpp:112`)
    while beat > 0 && (beat > own_ticks.max(prev_ticks) || tick % beat != 0) {
        beat /= 2;
        if beat < 60 {
            beat = own_ticks.max(1);
            break;
        }
    }
    let beat_duration = match beat {
        1920 => 2,
        960 => 3,
        480 => 4,
        240 => 5,
        120 => 6,
        _ => 7,
    };
    let by_type = groups.beam_mode(tick, lookup_duration);
    let by_pos = groups.beam_mode(tick, beat_duration);
    let mut mode = if matches!(by_type, BeamMode::Auto) {
        by_pos
    } else {
        by_type
    };
    if matches!(mode, BeamMode::Auto) {
        mode = if tick == 0 {
            BeamMode::Begin
        } else {
            BeamMode::Mid
        };
    }
    mode
}

/// Beam modes of one voice's chord/rests in a measure, in event order.
/// Each event is `(is_rest, duration, dots, tick, explicit beam mode)` with
/// `tick` relative to the measure in MuseScore ticks (`DIVISION` 480 per
/// quarter). Kept next to `beam_mode_for` so the atom pass and its tests
/// exercise the same `Groups::actualBeamMode` entry point.
#[cfg(test)]
fn beam_modes_for_voice(
    events: &[(bool, u8, u8, i32, BeamMode)],
    denominator: u8,
    groups: &BeamGroups,
) -> alloc::vec::Vec<BeamMode> {
    let mut beats: alloc::vec::Vec<Option<(u8, u8)>> = alloc::vec::Vec::new();
    if denominator == 4 {
        for &(is_rest, duration, dots, tick, _) in events {
            let _ = is_rest; // `groups.cpp:181-192` scans rests too
            let beat = (tick / 480).max(0) as usize;
            if beats.len() <= beat {
                beats.resize(beat + 1, None);
            }
            let value = (duration, dots);
            beats[beat] = Some(match beats[beat] {
                Some(minimum) => shorter_duration(minimum, value),
                None => value,
            });
        }
    }
    let mut result = alloc::vec::Vec::with_capacity(events.len());
    let mut previous = 0;
    for &(is_rest, duration, dots, tick, explicit) in events {
        let minimum = subdivision_min(denominator, tick, &beats);
        result.push(beam_mode_for(
            explicit,
            is_rest,
            (duration, dots),
            tick,
            previous,
            groups,
            minimum,
        ));
        previous = duration_ticks(duration, dots);
    }
    result
}

pub fn rest_name(duration: u8) -> &'static str {
    // // Port of `Rest::getSymbol` (`rest.cpp:246-284`): `V_LONG` is
    // `restLonga` and `V_BREVE` is `restDoubleWhole`.
    match duration {
        0 => "restLonga",
        1 => "restDoubleWhole",
        2 => "restWhole",
        3 => "restHalf",
        5 => "rest8th",
        6 => "rest16th",
        7 => "rest32nd",
        8 => "rest64th",
        9 => "rest128th",
        10 => "rest256th",
        11 => "rest512th",
        12 => "rest1024th",
        _ => "restQuarter",
    }
}

/// True for the duration codes that carry a stem.
/// // Port of `TDuration::hasStem` (`durationtype.cpp:222-241`): long and
/// half through 1024th have a stem; breve, whole, measure, zero and invalid
/// do not. The codes are those of `duration_code` above, where the long note
/// is 0 (MuseScore's `V_LONG` is listed explicitly in `hasStem`).
pub fn has_stem(duration: u8) -> bool {
    duration == 0 || (3..=12).contains(&duration)
}

/// // Port of `horizontalspacing.cpp:805-812` (`durationStretchForTicks`):
/// `measureSpacing^log2(ticks / quarter)` with the 4.7.4 default slope 1.5.
/// The values below are that formula in 1/1024, precomputed for power-of-two
/// durations; `dots` multiplies the ratio by `2 - 2^-dots` (`:206-215` of
/// `durationtype.cpp`). No floating point is needed in the `no_std` crate.
/// // Port of `horizontalspacing.cpp:773-803`
/// (`durationStretchForMMRests`): a collapsed group is as wide as a
/// `timeSig` rest plus up to `mmRestMaxWidthIncrease` (8) extra
/// `1/denominator` steps. Base = `timeSig` (default `mmRestConstantWidth`
/// false), increment = `1/denominator`, so
/// `result = (numerator + min(count - 2, 8)) / denominator` in whole notes.
pub fn mmrest_stretch(count: u16, numerator: i64, denominator: i64, slope: f64) -> i32 {
    let denominator = i32::try_from(denominator).unwrap_or(4).max(1);
    let numerator = i32::try_from(numerator).unwrap_or(4).max(1);
    let increment_count = (i32::from(count).saturating_sub(2)).clamp(0, 8);
    // 1920 ticks per whole note; quarter = 480 ticks.
    let result_ticks = (numerator + increment_count) * 1920 / denominator;
    crate::spacing::duration_stretch(slope, result_ticks.max(1), 480)
}

pub fn duration_stretch(duration: u8, dots: u8) -> i32 {
    const BASE: [i32; 13] = [
        3456, 2304, 2304, 1536, 1024, 683, 455, 303, 202, 135, 90, 60, 40,
    ];
    const DOT: [i32; 4] = [1024, 1298, 1421, 1479];
    let base = BASE.get(usize::from(duration)).copied().unwrap_or(1024);
    let factor = DOT[usize::from(dots.min(3))];
    (base * factor) / 1024
}

pub fn flag_name(duration: u8, up: bool) -> Option<&'static str> {
    match (duration, up) {
        (5, true) => Some("flag8thUp"),
        (5, false) => Some("flag8thDown"),
        (6, true) => Some("flag16thUp"),
        (6, false) => Some("flag16thDown"),
        (7, true) => Some("flag32ndUp"),
        (7, false) => Some("flag32ndDown"),
        (8, true) => Some("flag64thUp"),
        (8, false) => Some("flag64thDown"),
        (9, true) => Some("flag128thUp"),
        (9, false) => Some("flag128thDown"),
        _ => None,
    }
}

/// // Port of `chordlayout.cpp:1626-1643` (`computeAutoStemDirection`):
/// pair the outermost notes around the middle line, sum the two distances,
/// and take the first non-zero sum (positive means up).
///
/// `noteDistances` is `note->line() - centerLine` (`chord.cpp`, via
/// `stemlayout.cpp:71` where the middle line is `(staffLines - 1) * 2`).
pub(crate) fn auto_stem_up(lines: &[i32]) -> bool {
    if lines.is_empty() {
        return true;
    }
    let center = 4; // (5 lines - 1) * 2 / 2 : middle line in half-spaces
    let mut left = 0usize;
    let mut right = lines.len().saturating_sub(1);
    while left <= right {
        let sum = (lines[left] - center) + (lines[right] - center);
        if sum != 0 {
            return sum > 0; // higher notes (smaller line) get down stems
        }
        if left == right {
            break;
        }
        left += 1;
        right -= 1;
    }
    // `computeAutoStemDirection` returns 0 when the notes cancel out, and
    // `computeUp` sets `up = direction > 0`: a note on the middle line (or a
    // symmetric chord) gets a **down** stem. The old default of `true` put
    // every middle-line stem on the wrong side of its notehead.
    false
}

/// // Port of `chordlayout.cpp:1564-1588`: an explicit stem direction wins
/// when there is no beam (P1 has no beams). When the staff has voices
/// (`crate::voices`) the
/// stems are forced by track parity (`computeUp`: `track() % 2 == 0`);
/// otherwise the automatic rule applies.
fn stem_up(lines: &[i32], explicit: StemDirection, multi_voice: bool, track: u32) -> bool {
    match explicit {
        StemDirection::Up => true,
        StemDirection::Down => false,
        StemDirection::Auto => {
            if multi_voice {
                track.is_multiple_of(2)
            } else {
                auto_stem_up(lines)
            }
        }
    }
}

/// One chord of a segment, reduced to the fields used by the up/down voice
/// collision rules of `ChordLayout::calculateChordOffsets`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CollisionChord {
    pub(crate) up: bool,
    /// Lowest line of an up-stem chord (largest line number).
    pub(crate) low: i32,
    /// Highest line of a down-stem chord (smallest line number).
    pub(crate) high: i32,
    pub(crate) dots: u8,
    pub(crate) duration: u8,
    pub(crate) notes: usize,
    /// A single-note chord whose head is hidden.
    pub(crate) hidden: bool,
    /// Widest notehead of the chord, as returned by `layoutChords2`
    /// (`chordlayout.cpp:2316-2426`, `maxWidth`): a whole note is wider than
    /// a black head, and `maxUpWidth`/`maxDownWidth` use the real width.
    pub(crate) head_width: i32,
}

/// What `layoutChords1` weighs for one chord.
pub(crate) fn collision_chord(chord: &ChordAtom) -> CollisionChord {
    let line = |note: &NoteAtom| note.line;
    CollisionChord {
        up: chord.stem_up,
        low: chord.notes.iter().map(line).max().unwrap_or(4),
        high: chord.notes.iter().map(line).min().unwrap_or(4),
        dots: chord.dots,
        duration: chord.duration,
        notes: chord.notes.len(),
        hidden: matches!(chord.notes.as_slice(), [note] if note.hidden),
        // `layoutChords2` returns the widest head of the chord
        // (`chordlayout.cpp:2316-2426`), used by
        // `maxUpWidth`/`maxDownWidth` (`:1727-1752`).
        head_width: chord
            .notes
            .iter()
            .map(|note| glyph_width(note.head))
            .max()
            .unwrap_or_else(|| glyph_width("noteheadBlack")),
    }
}

/// Effective notehead type of a duration code, `TDuration::headType`
/// (`durationtype.cpp:164-199`): long and breve are breve heads, whole (and
/// the measure rest) a whole head, half a half head, and everything shorter
/// a quarter head.
fn duration_head_type(duration: u8) -> NoteHeadType {
    match duration {
        0 | 1 => NoteHeadType::Breve,
        2 => NoteHeadType::Whole,
        3 => NoteHeadType::Half,
        _ => NoteHeadType::Quarter,
    }
}

/// `chordlayout.cpp:1997-2003` (`shareHeads`): two noteheads may be fused
/// only when both chords are single-note, carry the same number of dots, both
/// have a stem (`TDuration::hasStem`, `durationtype.cpp:222-240`) and their
/// heads are of the same type. A breve or a whole is stemless, and a whole
/// and a half are different head types even though both are white.
fn shareable_heads(a: CollisionChord, b: CollisionChord) -> bool {
    a.notes == 1
        && b.notes == 1
        // Exactly one invisible head forces the sharing
        // (`chordlayout.cpp:1997-2006`).
        && (a.hidden != b.hidden
            || (a.dots == b.dots
                && has_stem(a.duration)
                && has_stem(b.duration)
                && duration_head_type(a.duration) == duration_head_type(b.duration)))
}

/// Widest notehead of one stem direction, as `maxUpWidth`/`maxDownWidth`
/// (`chordlayout.cpp:1727-1752`): the real width of the widest chord, never
/// below the nominal black head.
fn voice_max_width(chords: &[CollisionChord], voice: &[usize]) -> i32 {
    let nominal = glyph_width("noteheadBlack");
    voice
        .iter()
        .map(|&index| chords[index].head_width.max(nominal))
        .max()
        .unwrap_or(nominal)
}

/// Horizontal offsets of chords that collide with the opposite-stem voice,
/// ported from `ChordLayout::calculateChordOffsets`
/// (`chordlayout.cpp:1887-2130`). Unisons whose heads can be shared
/// (`shareable_heads`, `shareHeads`) keep one notehead; a second shifts the
/// down-stem chord so that the two stems align; overlapping notes shift the
/// up-stem chord by a head width plus 0.15 sp, or 0.1 sp when only the up
/// voice is dotted (`chordlayout.cpp:2112-2113`).
pub(crate) fn voice_collision_offsets(
    chords: &[CollisionChord],
    strokes: Strokes,
) -> alloc::vec::Vec<i32> {
    let mut offsets = alloc::vec![0; chords.len()];
    let head = glyph_width("noteheadBlack");
    let ups: alloc::vec::Vec<usize> = chords
        .iter()
        .enumerate()
        .filter(|(_, chord)| chord.up)
        .map(|(index, _)| index)
        .collect();
    let downs: alloc::vec::Vec<usize> = chords
        .iter()
        .enumerate()
        .filter(|(_, chord)| !chord.up)
        .map(|(index, _)| index)
        .collect();
    if ups.is_empty() || downs.is_empty() {
        return offsets;
    }
    let bottom_up = ups
        .iter()
        .map(|&index| chords[index].low)
        .max()
        .unwrap_or(0);
    let top_down = downs
        .iter()
        .map(|&index| chords[index].high)
        .min()
        .unwrap_or(0);
    let separation = top_down - bottom_up;
    let up_dots = ups.iter().any(|&index| chords[index].dots > 0);
    let down_dots = downs.iter().any(|&index| chords[index].dots > 0);
    if separation == 1 {
        if up_dots && !down_dots {
            for &index in &ups {
                offsets[index] = head + SP / 10;
            }
        } else {
            // Align the stems of the two voices (`chordlayout.cpp:1902-1912`).
            for &index in &downs {
                offsets[index] = head - strokes.stem_width;
            }
        }
    } else if separation == 0 {
        // // Port of `ChordLayout::calculateChordOffsets`
        // (`chordlayout.cpp:1924-2140`): exact unison. When the heads can
        // be shared (`shareHeads`, :1946-2004) no offset is applied.
        // Otherwise, in order (`chordlayout.cpp:2111-2117`):
        //   1. conflict && upDots && !downDots
        //        -> upOffset   = maxDownWidth + 0.1 sp   (`:2112-2113`)
        //   2. conflictUnison && separation == 0 && (!downGrace || upGrace)
        //        -> downOffset = maxUpWidth   + 0.15 sp  (`:2114-2115`)
        //   3. conflictUnison (here: grace condition false)
        //        -> upOffset   = maxDownWidth + 0.15 sp  (`:2116-2117`)
        // Grace flags are not exposed by `CollisionChord`, so branch 2 is
        // taken whenever branch 1 does not apply (equivalent to assuming
        // `!downGrace || upGrace`, i.e. no grace notes on the down voice).
        let shareable = ups.iter().all(|&up| {
            downs
                .iter()
                .all(|&down| shareable_heads(chords[up], chords[down]))
        });
        if !shareable {
            let max_up_width = voice_max_width(chords, &ups);
            let max_down_width = voice_max_width(chords, &downs);
            if up_dots && !down_dots {
                for &index in &ups {
                    offsets[index] = max_down_width + SP / 10; // 0.1 sp (`chordlayout.cpp:2113`)
                }
            } else {
                for &index in &downs {
                    offsets[index] = max_up_width + 154; // 0.15 sp (`chordlayout.cpp:2115`)
                }
            }
        }
    } else if separation < 0 {
        // Port of `chordlayout.cpp:2112-2117` for overlapping notes (not a
        // true unison, separation < 0) that cannot share heads: the dotted
        // up voice wins the first branch and shifts by 0.1 sp; otherwise the
        // up-stem chord shifts by 0.15 sp.
        let shareable = ups.iter().all(|&up| {
            downs.iter().all(|&down| {
                let a = chords[up];
                let b = chords[down];
                // This branch folds a true unison and a second together:
                // keep the exact-duration requirement, because the C++ loop
                // also forces `shareHeads = false` on a second
                // (`chordlayout.cpp:2007-2017`) while `shareable_heads`
                // alone would fuse two stemmed durations of the same head
                // type (a quarter and an eighth).
                a.duration == b.duration && shareable_heads(a, b)
            })
        });
        if !shareable {
            let shift = if up_dots && !down_dots {
                SP / 10 // 0.1 sp (`chordlayout.cpp:2113`)
            } else {
                154 // 0.15 sp (`chordlayout.cpp:2117`)
            };
            for &index in &ups {
                offsets[index] = head + shift;
            }
        }
    }
    offsets
}

/// Whether this collision group is an exact unison whose noteheads are shared
/// (`chordlayout.cpp:1946-2004`, `shareHeads`): same pitch height, same
/// effective head type, same dots, single notes with stems, opposite stem
/// directions.
fn shared_unison(chords: &[CollisionChord]) -> bool {
    let ups: alloc::vec::Vec<usize> = chords
        .iter()
        .enumerate()
        .filter(|(_, chord)| chord.up)
        .map(|(index, _)| index)
        .collect();
    let downs: alloc::vec::Vec<usize> = chords
        .iter()
        .enumerate()
        .filter(|(_, chord)| !chord.up)
        .map(|(index, _)| index)
        .collect();
    if ups.is_empty() || downs.is_empty() {
        return false;
    }
    let bottom_up = ups
        .iter()
        .map(|&index| chords[index].low)
        .max()
        .unwrap_or(0);
    let top_down = downs
        .iter()
        .map(|&index| chords[index].high)
        .min()
        .unwrap_or(0);
    if top_down - bottom_up != 0 {
        return false;
    }
    ups.iter().all(|&up| {
        downs
            .iter()
            .all(|&down| shareable_heads(chords[up], chords[down]))
    })
}

/// // Port of `StemLayout::minStaffOverlap` (`stemlayout.cpp:162-183`): the
/// middle-line target in quarter spaces.
pub(crate) fn min_staff_overlap(
    up: bool,
    staff_lines: i32,
    beam_count: i32,
    has_hook: bool,
    beam_spacing: f64,
    use_wide_beams: bool,
    is_full_size: bool,
) -> i32 {
    let mut beam_overlap = 8i32;
    if is_full_size {
        if beam_count == 3 && !has_hook {
            beam_overlap = 12;
        } else if beam_count >= 4 && !has_hook {
            beam_overlap = ((f64::from(beam_count - 4) * beam_spacing)
                + if use_wide_beams { 16.0 } else { 14.0 }) as i32;
        }
    }
    let staff_line_offset = if is_full_size { 1 } else { 4 };
    let staff_overlap = beam_overlap.min((staff_lines - staff_line_offset) * 4);
    if !up {
        return staff_overlap;
    }
    (staff_lines - 1) * 4 - staff_overlap
}

/// // Port of `StemLayout::calcDefaultStemLength` (`stemlayout.cpp:42-160`):
/// all internal arithmetic is in quarter spaces; with line distance 1 and
/// magnitude 1, `defaultStemLength = stemLength * 4 = 14`, `quarterSpacesPerLine
/// = floor(lineDistance * 2) = 2`, `chordHeight = (downLine - upLine) * 2`,
/// `shortestStem = 2.5 * 4 = 10` and the final length is
/// `chordHeight / 4 * sp + stemLength / 4 * sp`, to which the middle-line
/// extension of `:122-159` is added. Beam additions, the per-beam shortening
/// table and the beamed minimum are ported from `stemlayout.cpp:326-397` and
/// `:415-471` below.
pub(crate) fn stem_length(
    lines: &[i32],
    heads: &[&str],
    up: bool,
    duration: u8,
    beams: u8,
    beamed: bool,
) -> i32 {
    stem_length_at_least(lines, heads, up, duration, beams, beamed, 0)
}

/// [`stem_length`] for a chord of intrinsic magnitude `mag` in 1/1024
/// (`Chord::intrinsicMag()`, 1024 for a normal chord, 717 for a grace note).
pub(crate) fn stem_length_mag(
    lines: &[i32],
    heads: &[&str],
    up: bool,
    duration: u8,
    beams: u8,
    beamed: bool,
    mag: i32,
) -> i32 {
    stem_length_at_least_mag(lines, heads, up, duration, beams, beamed, 0, mag)
}

/// [`stem_length`] with a further minimum in quarter spaces, the one a
/// single-chord tremolo asks of `calcMinStemLength` (`crate::tremolos`).
pub(crate) fn stem_length_at_least(
    lines: &[i32],
    heads: &[&str],
    up: bool,
    duration: u8,
    beams: u8,
    beamed: bool,
    minimum: i32,
) -> i32 {
    stem_length_at_least_mag(lines, heads, up, duration, beams, beamed, minimum, 1024)
}

/// [`stem_length_at_least`] with the chord's intrinsic magnitude in 1/1024.
///
/// The normal (`mag == 1024`) path keeps the measured results of
/// `StemLayout::calcDefaultStemLength` and its traditional-hook cap
/// (`stemlayout.cpp:390-391`: `reduction = std::min(reduction, 1)`). A
/// smaller magnitude uses the scale-dependent parts of
/// `StemLayout::calcDefaultStemLength`: `stemEndPositionMag`
/// (`stemlayout.cpp:81-83, 99-101`), the `intrinsicMag() < 1` branch of
/// `maxReduction` (`:373-378`, traditional hook also capped at one quarter),
/// `shortestStem` with `extraHeight` divided by the magnitude (`:67-69`),
/// `minStaffOverlap` with `isFullSize = false` (`:162-182`) and the final
/// length with the magnitude on the stem part only (`:120`).
#[allow(clippy::too_many_arguments)] // calcDefaultStemLength inputs plus the intrinsic magnitude
pub(crate) fn stem_length_at_least_mag(
    lines: &[i32],
    heads: &[&str],
    up: bool,
    duration: u8,
    beams: u8,
    beamed: bool,
    minimum: i32,
    mag: i32,
) -> i32 {
    if lines.is_empty() {
        return 3584;
    }
    let mag = mag.max(1);
    let small = mag < 1024;
    // // Port of `stemlayout.cpp:60-63`: `extraHeight` reads the stem anchor
    // of `upNote()` for an up stem and of `downNote()` for a down stem. The
    // model stores the notes in pitch order, so those are the last and first
    // heads respectively (`chord.cpp:107-164`). `extraHeight` is divided by
    // `intrinsicMag()` (`stemlayout.cpp:60-61`).
    let anchor_head = if up { heads.last() } else { heads.first() };
    let anchor_units = anchor_head.map_or(40, |name| stem_anchor_units(name, up));
    let abs_anchor = i64::from(anchor_units).abs();
    let shortest_qs = if small {
        ((10 * 250 * i64::from(mag) + abs_anchor * 4 * 1024) / (250 * i64::from(mag))) as i32
    } else {
        10 + (abs_anchor * 4 / 250) as i32
    };
    let top = *lines.iter().min().unwrap();
    let bottom = *lines.iter().max().unwrap();
    let chord_height_qs = (bottom - top) * 2;
    // `hook()`: a duration below a quarter carries traditional flags unless
    // it is attached to a beam (`chord.cpp:1067-1075`, styledef.cpp:216).
    let hook = beams > 0 && !beamed;
    let beam_count = if hook { 0 } else { usize::from(beams) };
    // // Port of `stemlayout.cpp:326-342` (`stemLengthBeamAddition`).
    let beam_addition = if hook || beams < 3 {
        0
    } else if beams == 3 {
        2
    } else {
        (i32::from(beams) - 3) * 3
    };
    let default_qs = 14 + beam_addition;
    let mut stem_qs = default_qs;
    let full_size = !small;
    let middle_line_qs = min_staff_overlap(up, 5, i32::from(beams), hook, 3.0, false, full_size);
    // // Port of `stemlayout.cpp:77-117`: with `shortStemStartLocation` 1 the
    // shortening starts at 3 (up) / 19 (down) quarter spaces outside the staff.
    let short_start = 3;
    let down_short_start = (5 - 1) * (2 * 2) + short_start;
    let outside = if up {
        // `stemEndPositionMag = upLine * 2 - defaultStemLength * mag`
        // (`stemlayout.cpp:81-83`), in quarter spaces scaled by 1024.
        let end_mag = i64::from(top) * 2 * 1024 - i64::from(default_qs) * i64::from(mag);
        if end_mag <= -i64::from(short_start) * 1024 {
            let floor_qs = end_mag.div_euclid(1024);
            Some((floor_qs + i64::from(short_start)).abs() as i32)
        } else {
            None
        }
    } else {
        // `stemEndPositionMag = downLine * 2 + defaultStemLength * mag`
        // (`stemlayout.cpp:99-101`).
        let end_mag = i64::from(bottom) * 2 * 1024 + i64::from(default_qs) * i64::from(mag);
        if end_mag >= i64::from(down_short_start) * 1024 {
            let ceil_qs = (end_mag + 1023).div_euclid(1024);
            Some((ceil_qs - i64::from(down_short_start)).abs() as i32)
        } else {
            None
        }
    };
    if let Some(extension) = outside {
        // // Port of `StemLayout::maxReduction` (`stemlayout.cpp:345-397`),
        // rows indexed by beam count, columns by extension in half-spaces.
        const REDUCTIONS: [[i32; 5]; 4] = [
            [1, 2, 3, 4, 4],
            [0, 1, 2, 3, 3],
            [0, 1, 1, 1, 1],
            [0, 0, 0, 1, 1],
        ];
        let half_spaces = (extension / 2).min(4) as usize;
        let row = REDUCTIONS.get(beam_count).copied().unwrap_or([0; 5]);
        let mut reduction = row[half_spaces];
        if small {
            // `stemlayout.cpp:373-378`: below full size the only exception is
            // the traditional hook, capped at half a space (one quarter).
            if hook {
                reduction = reduction.min(1);
            }
        } else {
            // Exceptions for normal-sized chords (`stemlayout.cpp:384-391`).
            if beam_count == 1 && half_spaces < 2 {
                reduction = 2;
            } else if beam_count == 3 && half_spaces == 3 {
                reduction = 0;
            }
            if hook {
                // Traditional flags cap the reduction for normal notes
                // (`stemlayout.cpp:390-391`, `hasTradHook` branch).
                reduction = reduction.min(1);
            }
        }
        stem_qs = (stem_qs - reduction).max(shortest_qs);
    } else {
        // // Port of `stemlayout.cpp:92-98,108-114` and
        // `StemLayout::stemOpticalAdjustment` (`:399-413`).
        let stem_end_position = if up {
            top * 2 - default_qs
        } else {
            bottom * 2 + default_qs
        };
        let skip_optical = if up {
            stem_end_position > middle_line_qs
        } else {
            stem_end_position < middle_line_qs
        };
        if !skip_optical {
            let beam_count = if beamed { i32::from(beams) } else { 0 };
            let hook_without_beam = hook && !beamed;
            let optical = if hook_without_beam || beam_count == 0 || beam_count > 2 {
                0
            } else if (stem_end_position + 4) % 4 == 2 {
                1
            } else {
                0
            };
            stem_qs -= optical;
            stem_qs = stem_qs.max(shortest_qs);
        }
    }
    // // Port of `StemLayout::calcMinStemLength` (`stemlayout.cpp:415-471`):
    // an inner stem of a beamed group must leave room for the beam height.
    let mut min_qs = shortest_qs;
    if beamed {
        const INNER: [i32; 4] = [10, 9, 8, 7];
        let beams_height = 3 * i32::from(beams) - 1;
        min_qs = min_qs.max(INNER[usize::from(beams).min(3)].max(minimum) + beams_height);
    } else {
        min_qs = min_qs.max(minimum);
    }
    stem_qs = stem_qs.max(min_qs);
    // // Port of `StemLayout::calc4BeamsException` (`stemlayout.cpp:473-491`).
    if beams == 4 && !hook {
        let staff_lines_half = (5 - 1) * 2;
        let difference = if up && top > staff_lines_half {
            top - staff_lines_half
        } else if !up && bottom < 0 {
            bottom.abs()
        } else {
            0
        };
        match difference {
            2 => stem_qs = stem_qs.max(21),
            3 | 4 => stem_qs = stem_qs.max(23),
            _ => {}
        }
    }
    // `stemlayout.cpp:120`: the intrinsic magnitude multiplies only the stem
    // length, never the chord height.
    let chord_fixed = chord_height_qs * 256;
    let stem_fixed = if !small {
        stem_qs * 256
    } else {
        ((i64::from(stem_qs) * 256 * i64::from(mag) + 512) / 1024) as i32
    };
    let final_fixed = chord_fixed + stem_fixed;
    // // Port of `stemlayout.cpp:122-159` and `minStaffOverlap` (`:165-182`):
    // a stem is extended until its far end reaches the middle staff line. The
    // target uses the scaled length and `isFullSize = !(isGrace || isSmall)`:
    // a small chord uses a staff-line offset of 4 and the default overlap 8.
    let start_qs = if up { bottom * 2 } else { top * 2 };
    let start_fixed = start_qs * 256;
    let stem_end_fixed = if up {
        start_fixed - final_fixed
    } else {
        start_fixed + final_fixed
    };
    let target_fixed = middle_line_qs * 256;
    let extra_fixed = if up {
        (stem_end_fixed - target_fixed).max(0)
    } else {
        (target_fixed - stem_end_fixed).max(0)
    };
    let _ = duration; // duration is only used through `beams` and `hook`.
    final_fixed + extra_fixed
}

pub(crate) fn bar_code(kind: BarLineType) -> BarCode {
    crate::barline_types::code(kind)
}

/// First explicit `BarLine` element of `measure` on `staff_index` in a segment
/// of one of `kinds`, used for its `spanFromOffset`/`spanToOffset`.
fn bar_element<'a>(
    measure: &'a Measure,
    staff_index: usize,
    kinds: &[SegmentType],
) -> Option<&'a BarLine> {
    for segment in measure
        .segments
        .iter()
        .rev()
        .filter(|segment| kinds.contains(&segment.kind))
    {
        for (track, item) in segment.iter_elements() {
            if let SegmentItem::BarLine(bar) = item {
                if track.staff().index() == staff_index {
                    return Some(bar);
                }
            }
        }
    }
    for segment in measure
        .segments
        .iter()
        .rev()
        .filter(|segment| kinds.contains(&segment.kind))
    {
        for (_, item) in segment.iter_elements() {
            if let SegmentItem::BarLine(bar) = item {
                return Some(bar);
            }
        }
    }
    None
}

/// End bar line of one source measure as the page draws it: a trailing
/// `SegmentType::BarLine` segment replaces `Measure::end_bar_line`
/// (`MeasureLayout::barLinesSetSpan`, `measurelayout.cpp:1552-1583`).
///
/// The multi-measure rest is the case that needs it: `createMMRest`
/// (`measurelayout.cpp:243-275`) copies the end bar line segment of the
/// *last* underlying measure onto the MMRest, while the atom of the rest is
/// built from the first measure of the group.
fn measure_end_bar(
    measure: &Measure,
    staff_index: usize,
) -> (BarCode, crate::barline_types::BarSpan) {
    let closing = measure
        .segments
        .iter()
        .enumerate()
        .filter_map(|(number, segment)| {
            if segment.kind != SegmentType::BarLine {
                return None;
            }
            let bar = segment.iter_elements().find_map(|(_, item)| match item {
                SegmentItem::BarLine(bar) => Some(bar),
                _ => None,
            })?;
            let trailing = !measure
                .segments
                .iter()
                .skip(number + 1)
                .any(|next| next.kind == SegmentType::ChordRest);
            trailing.then(|| {
                (
                    bar_code(bar.kind),
                    crate::barline_types::span(bar.kind, Some(bar)),
                )
            })
        })
        .next_back();
    closing.unwrap_or_else(|| {
        let kind = measure.end_bar_line;
        let bar = bar_element(measure, staff_index, &[SegmentType::EndBarLine]);
        (bar_code(kind), crate::barline_types::span(kind, bar))
    })
}

/// Horizontal extent (in 1/1024 sp) by which a repeat bar's ink reaches to the
/// right of its anchor, per `place_repeat_barline` (`layout.rs`) and
/// `barLineWidth` in `ref-musescore/.../tlayout.cpp:1048-1063`. Used by the
/// spacing pass so the first symbol after a repeat bar clears the dots.
fn repeat_bar_right_extent(code: u8, style: &crate::bar_style::BarStyle) -> i32 {
    let crate::bar_style::BarStyle {
        thin,
        thick,
        end_distance: sep,
        dot_distance: dot_sep,
        ..
    } = *style;
    // `repeatDot` bbox width = 104 font units (SMuFL) = 426 in 1/1024 sp.
    let dot_width = glyph_width("repeatDot");
    match code {
        4 => thick / 2 + sep + thin + dot_sep + dot_width, // thick — thin — dots
        5 => thin / 2 + sep + thick,                       // dots — thin — thick
        6 => thin / 2 + sep + thick + sep + thin + dot_sep + dot_width, // dots—thin—thick—thin—dots
        _ => thin / 2,
    }
}

/// x coordinate just after a repeat bar whose ink reaches `repeat_bar_right_extent`
/// to the right of its anchor, leaving the normal `bar_note_distance` gap
/// (adjusted for the thin-bar half width already contained in that distance).
fn after_repeat_x(
    anchor: i32,
    code: u8,
    bar_note_distance: i32,
    style: &crate::bar_style::BarStyle,
) -> i32 {
    anchor + repeat_bar_right_extent(code, style) + (bar_note_distance - style.thin / 2)
}

/// Whether a chord has notes on the same or adjacent lines, in which case
/// `layoutChords2` mirrors a head (`crate::seconds`).
fn has_seconds(notes: &[NoteAtom]) -> bool {
    notes
        .iter()
        .zip(notes.iter().skip(1))
        // Hidden notes do not conflict (`chordlayout.cpp:2367`).
        .any(|(previous, note)| {
            !previous.hidden && !note.hidden && (note.line - previous.line).abs() <= 1
        })
}

/// Records the stable identity of every drawn note of a chord, so the curve
/// pass can resolve ties and slurs against the placed events.
fn record_note_places(
    note_places: &mut Vec<NotePlace>,
    chord: &scoretk_core::model::Chord,
    notes: &[NoteAtom],
    segment: u16,
    measure: usize,
    voice: u8,
    stem_up: bool,
) {
    for (index, note_id) in chord.notes.iter().enumerate() {
        let Some(note) = notes.iter().find(|note| note.id.note == index as u32) else {
            continue;
        };
        note_places.push(NotePlace {
            note: *note_id,
            end: CurveEnd {
                measure,
                segment,
                voice,
                note: Some(note.id),
            },
            stem_up,
        });
    }
}

/// Note atoms of one chord, with the written pitch (transposed back to the
/// written spelling) and the SMuFL head for its duration.
#[allow(clippy::too_many_arguments)] // chord, context, two transpositions, accidental state, identity
fn note_atoms(
    chord: &scoretk_core::model::Chord,
    score: &Score,
    duration: DurationType,
    bottom: i32,
    inverse: Option<Transpose>,
    extra: Option<Transpose>,
    // Key in force and accidentals already printed in this measure, for a
    // transposed render: the printed sign depends on both, exactly like the
    // key signature drawn next to it. `None` keeps the source's own signs.
    accidentals: Option<&mut AccidentalState>,
    stem_up: bool,
    identity: NoteIdentity,
) -> Vec<NoteAtom> {
    let mut accidentals = accidentals;
    let mut notes = Vec::new();
    for (index, id) in chord.notes.iter().enumerate() {
        let Some(note) = score.notes.get(id.index()) else {
            continue;
        };
        let head = crate::notehead::head_name(note.head, &note.head_group, duration, stem_up);
        // Written note of the staff, then `EngraveOptions::transpose_semitones`:
        // the model's `transpose_tpc` (`engraving/dom/transpose.cpp`) takes the
        // diatonic interval that keeps the key signature simplest (see
        // `transposition_interval`) while the pitch moves chromatically.
        let (written_tpc, written_pitch) =
            crate::written_pitch::written_pitch(note, inverse, extra);
        let (accidental, accidental_bracket) = match (extra, accidentals.as_deref_mut()) {
            // The correct accidental is the one MuseScore would print for the
            // transposed spelling: a sign only when the key in force (or an
            // earlier sign of the measure) does not already give that pitch.
            (Some(_), Some(state)) => (
                state
                    .check(written_tpc, written_pitch)
                    // A generated sign takes the note's visibility
                    // (`dom/note.cpp:2193`).
                    .filter(|_| note.visible)
                    .and_then(accidental_name),
                AccidentalBracket::None,
            ),
            _ => match note.accidental.filter(|a| a.visible) {
                Some(a) => {
                    let name = accidental_name(a.kind);
                    let bracket = if name.is_some() {
                        AccidentalBracket::of(&a)
                    } else {
                        AccidentalBracket::None
                    };
                    (name, bracket)
                }
                None => (None, AccidentalBracket::None),
            },
        };
        // The exporter's `n{index}` is the rank in `Chord::notes` (model
        // order), not the line-sorted position in this atom.
        let mut note_identity = identity;
        note_identity.note = index as u32;
        note_identity.source = note.source.map(|source| NoteSourceRange {
            offset: source.offset as u32,
            end: source.end as u32,
        });
        notes.push(NoteAtom {
            line: note_line(written_tpc, written_pitch, bottom),
            head,
            accidental,
            accidental_bracket,
            accidental_x: None,
            spelling: (written_tpc, written_pitch),
            id: note_identity,
            hidden: !note.visible,
            parentheses: note.parentheses,
            dot_offset: 0,
        });
    }
    notes.sort_by_key(|note| note.line);
    notes
}

/// Whether measured harmony/tempo shapes widen a measure's break width.
/// Disabled after the P4 measurement campaign (§9.23 of
/// `docs/agents/engraving.md`): with the faithful Edwin advances the best
/// variant kept 34/44 system breaks but reduced within-0.1-sp positions from
/// 365 to 350. Lyrics are handled separately by their own shape spacing.
pub const TEXT_WIDTH_SPACING: bool = false;

/// Lyric syllables reserve the space between *shapes of neighbouring
/// segments*, not each word's full width on its own segment (the §12.4 switch
/// did that and moved one file off its oracle breaks, 34 → 33/56). Port of
/// `HorizontalSpacing::minHorizontalDistance` over segment shapes
/// (`horizontalspacing.cpp:1216-1266`), where same-verse lyrics are
/// `NON_KERNING` (`:1785-1796`) and the padding comes from
/// `computePadding`/`computeLyricsPadding` (`:1438-1460`, `:1572-1604`).
pub const LYRIC_SHAPE_SPACING: bool = true;

/// Em sizes, in fixed staff spaces, of the text shapes that take part in
/// horizontal spacing. They must be the sizes the page pass will *draw*
/// (`layout::text_em`): a point size converted with the score's print
/// spatium is wrong on a screen whose staff space is not the print one, and
/// a zoomed-out staff then reserves far less than the drawn syllable width
/// (§ 36 of `docs/agents/engraving.md`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextMetrics {
    /// Lyric syllable em (`styledef.cpp:878`, `lyricsPosBelow` family).
    pub lyric_em: i32,
    /// Harmony symbol em (`computePadding`, `:1567-1581`).
    pub harmony_em: i32,
    /// Tempo text em (`computePadding`, `:1567-1581`): the lyric em, since
    /// the tempo text is drawn at the lyric size (deliberate departure for
    /// e-reader readability, see `place_directions`).
    pub tempo_em: i32,
    /// Whether chord symbols reserve their own width in the spacing pass.
    /// `TEXT_WIDTH_SPACING` keeps the other text families off the print path.
    pub harmony_spacing: bool,
    /// Minimum gap between two chord symbols, in fixed staff spaces. It is a
    /// *text* distance: 0.5 sp (`HARMONY_HARMONY_DISTANCE`, `styledef.cpp:357`)
    /// scaled by the same `lyricSize / 4.5` as the chord-symbol font.
    pub harmony_distance: i32,
    /// Ratio `lyricSize / 4.5` used to scale written text distances (the
    /// `lyricsMinDistance` and word gaps of the padding table).
    pub text_size_scale: f64,
}

/// `harmonyHarmonyDistance` scaled with the text size. It is a written
/// indication like the chord symbol itself: at `lyricSize = 9` the 0.5 sp
/// style gap becomes 1 sp. Without an explicit MEI value the style is kept.
fn scaled_harmony_distance(lyric_size: f64) -> i32 {
    (crate::style::HARMONY_HARMONY_DISTANCE as f64 * lyric_size.max(0.0)
        / crate::options::VEROVIO_LYRIC_SIZE)
        .round() as i32
}

impl TextMetrics {
    /// Metrics of the score's print geometry: the default path, identical to
    /// the pre-screen layout because `PageSpec::from_score` keeps the score's
    /// own spatium and lyric font size.
    pub fn from_style(style: &StyleSettings, text_scale: f64) -> Self {
        let lyric_em = crate::layout::text_em(
            style.lyrics_font_size,
            style.spatium_mm,
            style.lyrics_font_spatium_dependent,
            text_scale,
        );
        Self {
            lyric_em,
            harmony_em: crate::layout::text_em(
                crate::style::HARMONY_FONT_SIZE,
                style.spatium_mm,
                true,
                text_scale,
            ),
            // The tempo text follows the lyric size, like a rehearsal mark.
            tempo_em: lyric_em,
            harmony_spacing: true,
            harmony_distance: crate::style::HARMONY_HARMONY_DISTANCE,
            text_size_scale: 1.0,
        }
    }

    /// Metrics of the page actually engraved. `PageSpec::spatium_mm` is the
    /// staff space that reaches the display list, so a 0.35 zoomed screen
    /// measures each point in many more staff spaces than the print page.
    pub fn from_page(spec: &PageSpec) -> Self {
        Self {
            lyric_em: crate::layout::lyric_em(spec),
            harmony_em: crate::layout::harmony_em(spec),
            // The atom must reserve the em the page pass will draw: the
            // tempo text is drawn at the lyric em (see `place_directions`).
            tempo_em: crate::layout::lyric_em(spec),
            harmony_spacing: true,
            harmony_distance: scaled_harmony_distance(
                spec.lyric_size_mei
                    .unwrap_or(crate::options::VEROVIO_LYRIC_SIZE),
            ),
            text_size_scale: spec
                .lyric_size_mei
                .unwrap_or(crate::options::VEROVIO_LYRIC_SIZE)
                / crate::options::VEROVIO_LYRIC_SIZE,
        }
    }

    /// Lyric em of one staff whose magnitude is `mag` (1024 = 1.0).
    ///
    /// // Port of `TextFragment::font` (`dom/textbase.cpp:859-925`): a lyric
    /// syllable is a staff item, so `t->spatium()` already carries
    /// `Staff::staffMag` (`staff.cpp:977-1004`) and the point size it draws
    /// with is `style size * mag`. The atom pass must reserve that width, or a
    /// reduced part keeps the full-size syllable spacing while its glyphs are
    /// drawn at half size. Harmony and tempo widths are left untouched: they
    /// belong to the system (`systemFlag`) and keep the page's em.
    pub fn with_lyric_mag(self, mag: i32) -> Self {
        if mag == 1024 {
            return self;
        }
        Self {
            lyric_em: self.lyric_em * mag / 1024,
            ..self
        }
    }
}

/// Widths of the three text families attached to a chord/rest segment:
/// lyrics, harmony symbols and tempo. Index 0/1/2 respectively; zero means
/// the segment carries none of that family.
///
/// // Port of `horizontalspacing.cpp:1438-1604` (`computePadding`): the real
/// Edwin advances give each item's shape width. A character-count estimate
/// previously moved 17 of 44 system breaks away from the oracle; even adding
/// the measured full width to the segment still moved 3 of 44, because
/// MuseScore only separates *neighbouring* shapes that would overlap.
fn attached_text_widths(segment: &scoretk_core::model::Segment, metrics: TextMetrics) -> [i32; 3] {
    let lyric_em = metrics.lyric_em;
    let mut widths = [0; 3];
    if segment.kind == SegmentType::ChordRest {
        for (_, item) in segment.iter_elements() {
            let SegmentItem::ChordRest(chord_rest) = item else {
                continue;
            };
            for lyrics in &chord_rest.lyrics {
                widths[0] = widths[0].max(text_width(&lyrics.text, lyric_em, false, false));
            }
        }
    }
    let harmony_em = metrics.harmony_em;
    let tempo_em = metrics.tempo_em;
    for annotation in &segment.annotations {
        let index = match &annotation.annotation {
            Annotation::Harmony(_) => Some(1),
            Annotation::Tempo(_) => Some(2),
            _ => None,
        };
        if let Some(index) = index {
            let em = if index == 1 { harmony_em } else { tempo_em };
            let fallback;
            let text = if index == 1 {
                match &annotation.annotation {
                    Annotation::Harmony(harmony) if harmony.text.is_empty() => {
                        fallback = harmony.name.as_str();
                        fallback
                    }
                    _ => annotation.text(),
                }
            } else {
                annotation.text()
            };
            // A chord symbol is left aligned at its segment x: its shape is
            // the Edwin *ink* box, not the sum of advances. Reserving the
            // advance let 'm' overhang the gap and left two labels touching.
            let width = if index == 1 {
                let (left, right) = crate::layout::text_ink_bounds(text, em, false, false);
                (right - left).max(0)
            } else {
                text_width(text, em, false, false)
            };
            widths[index] = widths[index].max(width);
        }
    }
    widths
}

/// Ink width of the chord symbols attached to any segment (not only a
/// ChordRest one): LilyPond's `ChordNames` grid also puts them on header and
/// bar-line segments, and they must take part in the same spacing.
fn harmony_annotation_width(segment: &scoretk_core::model::Segment, em: i32) -> i32 {
    let mut width = 0;
    for annotation in &segment.annotations {
        if let Annotation::Harmony(harmony) = &annotation.annotation {
            // Same display text as `place_directions`: LilyPond's ChordNames
            // reader keeps the label in `name` and leaves `text` empty.
            let text = if harmony.text.is_empty() {
                harmony.name.as_str()
            } else {
                harmony.text.as_str()
            };
            let (left, right) = crate::layout::text_ink_bounds(text, em, false, false);
            width = width.max((right - left).max(0));
        }
    }
    width
}

/// Horizontal demand of a chord symbol: its drawn ink plus the scaled
/// `harmonyHarmonyDistance` after the previous label's ink. The extra 128
/// fixed units cover the rounding of Edwin outlines and of the stretched grid.
/// This is a *demand*, not a shift: the caller takes the max with the lyric and
/// note demands and applies it once per segment.
fn harmony_reserve_deficit(
    x: i32,
    last: (i32, i32),
    width: i32,
    distance: i32,
    measure_origin: i32,
) -> i32 {
    if width == 0 || last.1 == 0 {
        return 0;
    }
    let needed = last.1 + distance + 128;
    let have = measure_origin + x - last.0;
    (needed - have).max(0)
}

/// Records that the spans `from..to` of the segment table must keep at least
/// `needed` together (a note-collision or lyric distance,
/// `horizontalspacing.cpp:1216-1266`). `width` ends the last span when `to`
/// reaches past the last base. Each span keeps a proportional share, rounded
/// up so their sum can never fall below the demand; the last span is credited
/// with the reserve the caller is about to apply to it (`needed - total`), so
/// no share exceeds it. The rest of a span is duration spring and may be
/// squeezed.
pub(crate) fn reserve_minimum(
    minima: &mut [i32],
    bases: &[i32],
    width: i32,
    from: u16,
    to: u16,
    needed: i32,
) {
    let from = usize::from(from);
    let to = usize::from(to).min(bases.len());
    if needed <= 0 || from >= to {
        return;
    }
    let span =
        |index: usize| (bases.get(index + 1).copied().unwrap_or(width) - bases[index]).max(0);
    let total: i64 = (from..to).map(|index| i64::from(span(index))).sum();
    // The caller widens the last span by the shortfall, if any.
    let deficit = (i64::from(needed) - total).max(0);
    let capacity = total + deficit;
    if capacity <= 0 {
        return;
    }
    let needed = i64::from(needed);
    for index in from..to {
        let spring = i64::from(span(index)) + if index + 1 == to { deficit } else { 0 };
        let share = (needed * spring + capacity - 1) / capacity;
        if let Some(minimum) = minima.get_mut(index) {
            *minimum = (*minimum).max(share as i32);
        }
    }
}

/// Where a right-aligned item is stored: a clef event's origin or a breath
/// direction's right edge.
#[derive(Clone, Copy)]
enum RightTarget {
    Event(usize),
    Direction(usize),
}

impl RightTarget {
    fn place(
        self,
        right_edge: i32,
        box_: &crate::right_aligned::RightAlignedBox,
        events: &mut [Atom],
        directions: &mut [DirectionAtom],
    ) {
        match self {
            Self::Event(index) => {
                if let Some(event) = events.get_mut(index) {
                    event.x = right_edge - box_.right;
                }
            }
            Self::Direction(index) => {
                if let Some(direction) = directions.get_mut(index) {
                    direction.x = right_edge;
                }
            }
        }
    }
}

/// State of a right-aligned segment at the end of a measure, right-aligned
/// against the bar line once the whole measure is laid out
/// (`moveRightAlignedSegments`, `horizontalspacing.cpp:634-678`).
struct PendingEndRightAligned {
    segment: u16,
    target: RightTarget,
    box_: crate::right_aligned::RightAlignedBox,
    /// Lower bound from the previous shapes (`spaceAgainstPreviousSegments`,
    /// `horizontalspacing.cpp:391-412`); `None` when the measure has no shape
    /// before the item.
    previous: Option<crate::right_aligned::FromPrevious>,
    /// Scaled padding to the bar line (`paddingtable.cpp:123, 176-180`).
    barline_padding: i32,
}

/// State of a right-aligned segment waiting for the segment that follows it:
/// the item is placed against the following shape
/// (`moveRightAlignedSegments`, `horizontalspacing.cpp:634-678`) once that
/// shape is known, while its right edge is first bounded by the previous
/// shapes (`minHorizontalDistance`, `:1216-1283`).
struct PendingRightAligned {
    segment: u16,
    target: RightTarget,
    box_: crate::right_aligned::RightAlignedBox,
    /// Right edge required by the previous shapes (`spaceAgainstPreviousSegments`).
    right: i32,
    previous: crate::right_aligned::FromPrevious,
    /// Fallback gap to a non-chord segment (`after_clef_gap`, or 1.0 sp for
    /// a breath).
    gap: i32,
}

fn finish_pending_right_fallback(
    pending: PendingRightAligned,
    x: &mut i32,
    events: &mut [Atom],
    directions: &mut [DirectionAtom],
    segment_bases: &mut [i32],
    segment_minima: &mut [i32],
) {
    let next_x = (*x).max(pending.right + pending.gap);
    if let Some(base) = segment_bases.get_mut(usize::from(pending.segment)) {
        *base = next_x;
    }
    pending
        .target
        .place(pending.right, &pending.box_, events, directions);
    let needed = (pending.right - pending.previous.x) + pending.gap;
    reserve_minimum(
        segment_minima,
        segment_bases,
        next_x,
        pending.previous.segment,
        pending.segment,
        needed,
    );
    *x = next_x;
}

/// Reserves a text demand (lyric or chord-symbol distance) in both the total
/// minimum and the text-only minimum: the second compression level may only
/// give up note spacing, never this.
fn reserve_text(
    minima: &mut [i32],
    text_minima: &mut [i32],
    bases: &[i32],
    width: i32,
    from: u16,
    to: u16,
    needed: i32,
) {
    reserve_minimum(minima, bases, width, from, to, needed);
    reserve_minimum(text_minima, bases, width, from, to, needed);
}

/// Reserves the distance to a new chord symbol across the spans that separate
/// it from the previous one. A pair that crosses a measure boundary is
/// anchored at the start of this measure, or on the previous measure's
/// trailing span when the new label opens it (the span table is per measure).
#[allow(clippy::too_many_arguments)] // span table, both minima and the measure they anchor on
fn reserve_text_across(
    minima: &mut [i32],
    text_minima: &mut [i32],
    bases: &[i32],
    width: i32,
    seg: u16,
    last: Option<(usize, u16)>,
    measure: usize,
    previous_measure: Option<&mut MeasureAtom>,
    needed: i32,
) {
    let Some((last_measure, from)) = last else {
        return;
    };
    if last_measure == measure {
        reserve_text(minima, text_minima, bases, width, from, seg, needed);
    } else if seg > 0 {
        reserve_text(minima, text_minima, bases, width, 0, seg, needed);
    } else if let Some(previous) = previous_measure {
        let last = previous.segment_bases.len().saturating_sub(1);
        reserve_text(
            &mut previous.segment_minima,
            &mut previous.segment_text_minima,
            &previous.segment_bases,
            previous.width,
            last as u16,
            last as u16 + 1,
            needed,
        );
    }
}

/// Applies the segment's single combined reserve to the cursor, the shared
/// segment base and everything anchored on that segment. Both the atom widths
/// and the drawn grid then see the same x.
fn apply_segment_reserve(
    x: &mut i32,
    base: &mut i32,
    events: &mut [Atom],
    directions: &mut [DirectionAtom],
    ordinal: usize,
    segment: u16,
    deficit: i32,
) {
    if deficit == 0 {
        return;
    }
    *x += deficit;
    *base += deficit;
    for event in events.iter_mut() {
        if event.segment == segment {
            event.x += deficit;
        }
    }
    for direction in directions.iter_mut() {
        if direction.measure == ordinal && direction.segment == segment {
            direction.x += deficit;
        }
    }
}

/// Width a stanza label adds to the *left* of a syllable's shape.
///
/// // Port of the leading-verse-number handling of `LyricsLayout::layout`
/// (`lyricslayout.cpp:56-170`): MuseScore parses leading numbers/punctuation
/// out of the lyric text, keeps them in the item's high-resolution shape and,
/// with the default `lyricsAlignVerseNumber` (`styledef.cpp:85`), shifts the
/// pen left by that width so the syllable itself stays under the notehead.
/// `HorizontalSpacing::minHorizontalDistance` then spaces the *whole* shape
/// (`horizontalspacing.cpp:1216-1266`, `:1438-1465`). Our stanza label is a
/// separate display item right-aligned one word space before the syllable
/// (`layout.rs::place_stanza`): its ink starts at `syllable_left -
/// LYRIC_WORD_SPACE - advance + ink_left`, so it extends the shape by that
/// much on the left and must be reserved there, not merely added to the
/// syllable's symmetric width (which would reserve only half of it).
fn stanza_shape_extra(stanza: Option<&str>, em: i32) -> i32 {
    let Some(label) = stanza else {
        return 0;
    };
    if label.is_empty() {
        return 0;
    }
    let (ink_left, _) = crate::layout::text_ink_bounds(label, em, false, false);
    (LYRIC_WORD_SPACE + text_width(label, em, false, false) - ink_left).max(0)
}

/// Width of one verse's syllable on a segment, measured with the real Edwin
/// advances (`Lyrics::highResShape`, `lyricslayout.cpp:652-662`), plus the
/// extra leftward reach of a stanza label carried by that syllable. Several
/// voices can carry the same verse; the widest shape wins, as it does when
/// `minHorizontalDistance` walks all the shape elements of a staff
/// (`horizontalspacing.cpp:1223-1243`).
fn lyric_shape_widths(
    events: &[Atom],
    lyric_em: i32,
) -> Vec<(usize, i32, i32, LyricsSyllabic, i32)> {
    let mut shapes: Vec<(usize, i32, i32, LyricsSyllabic, i32)> = Vec::new();
    for event in events {
        for lyric in &event.lyrics {
            let (left, right) = crate::layout::text_ink_bounds(&lyric.text, lyric_em, false, false);
            let width = (right - left).max(0);
            let extra = stanza_shape_extra(lyric.stanza.as_deref(), lyric_em);
            if let Some(shape) = shapes.iter_mut().find(|shape| shape.0 == lyric.verse) {
                if width > shape.1 {
                    *shape = (lyric.verse, width, extra, lyric.syllabic, event.x);
                }
                // A label on a narrower voice still has to clear the previous
                // syllable: keep the widest leftward reach of that verse.
                shape.2 = shape.2.max(extra);
            } else {
                shapes.push((lyric.verse, width, extra, lyric.syllabic, event.x));
            }
        }
    }
    shapes
}

/// Minimum centre-to-centre distance of two consecutive syllables of one
/// verse. // Port of `minHorizontalDistance` (`horizontalspacing.cpp:
/// 1216-1266`): with centred lyrics (`lyricslayout.cpp:105-151`) each shape
/// extends half its width on either side of the segment x, and the pair is
/// `NON_KERNING` when both items are lyrics of the same verse (`:1785-1790`).
/// The padding is the `lyricsMinDistance` entry of the padding table
/// (`rendering/paddingtable.cpp:207-209`, `styledef.cpp:78`), floored at 0.1 sp
/// (`horizontalspacing.cpp:1218`). `computeLyricsPadding` (`:1583-1601`)
/// raises it to `lyricsDashMinLength + 2 * lyricsDashPad` for a `Begin`/
/// `Middle` syllable when `lyricsDashForce` is set, leaving room for the
/// hyphen; a word boundary instead keeps at least `LYRIC_WORD_SPACE` so that
/// two words do not read as one. `lyricsMelismaForce` is false in 4.7.4
/// (`styledef.cpp:96`), so a melisma needs no extra padding here.
fn lyric_pair_distance(
    previous: LyricsSyllabic,
    previous_width: i32,
    width: i32,
    style: &StyleSettings,
    text_scale: f64,
    lyric_em: i32,
) -> i32 {
    // `lyricsMinDistance` and the word space are written distances: they
    // follow "Taille du texte" like the glyphs themselves. At 4.5 (or without
    // the option) the factor is 1 and the print layout is unchanged.
    let table = (style.lyrics_min_distance_sp * SP as f64) as i32;
    let mut padding = ((table.max(SP / 10) as f64 * text_scale).round() as i32).max(1);
    if matches!(previous, LyricsSyllabic::Begin | LyricsSyllabic::Middle) {
        let dash_min = (style.lyrics_dash_min_length_sp * SP as f64) as i32;
        // Marge proportionnelle à la taille du texte (~1/4 em), comme le tracé.
        let dash_pad = lyric_em / 4;
        padding = padding.max(dash_min + 2 * dash_pad);
    } else {
        padding = padding.max((LYRIC_WORD_SPACE as f64 * text_scale).round() as i32);
    }
    (previous_width + width) / 2 + padding
}

/// Indices of the staves MuseScore actually engraves: a hidden/invisible
/// staff is skipped both in `SystemLayout::layoutSystem`
/// (`systemlayout.cpp:2477-2485`) and in `PageLayout::distributeStaves`
/// (`pagelayout.cpp:661`). Parts and excerpts are already flattened into
/// `score.staves`; hidden staves are *not* removed by the readers.
pub fn visible_staves(score: &Score) -> Vec<usize> {
    visible_staves_with_options(score, &EngraveOptions::default())
}

/// Same traversal with the runtime `exclude_parts` filter. // Port of
/// `Score::staff_shown` (`staff.cpp:1420-1423`): a part hidden by
/// `Part::setShow(false)` has no staff in a `System`, just like an excerpt
/// with that part removed.
pub fn visible_staves_with_options(score: &Score, options: &EngraveOptions) -> Vec<usize> {
    (0..score.staves.len())
        .filter(|&index| {
            let staff = &score.staves[index];
            score.staff_shown(StaffId::from_raw(index as u32))
                && options.part_shown(staff.part.index())
        })
        .collect()
}

/// Clef written at a measure's start tick on one staff.
///
/// // Port of `read206.cpp:2863-2874` and `read400/measurerw.cpp:360-382`:
/// a clef on the first tick is the staff's initial clef, not a later change.
/// Readers keep it in a `HeaderClef` segment; `Staff::default_clef` can stay
/// at its G default when only the first measure declares the clef (a 3.x
/// piano's second staff is the usual case).
pub(crate) fn initial_clef(
    score: &Score,
    staff_index: usize,
    measure_index: usize,
) -> Option<ClefType> {
    let measure = score.measures.get(measure_index)?;
    measure
        .segments
        .iter()
        .filter(|segment| segment.tick == measure.start_tick)
        .flat_map(|segment| segment.iter_elements())
        .filter(|(track, _)| track.staff().index() == staff_index)
        .find_map(|(_, item)| match item {
            SegmentItem::Clef(clef) => Some(shown_clef(*clef)),
            _ => None,
        })
}

/// Clef the engraver draws for a concert/transposed pair.
///
/// The engraver always draws the written pitch (`concertPitch` false, see
/// `compute_staff`), so this is the transposed half, exactly what
/// `Clef::clefType()` returns in MuseScore (`engraving/dom/clef.h`).
fn shown_clef(clef: Clef) -> ClefType {
    clef.transposed
}

/// Clef, key and time signature in force just before `measure_index`.
/// MuseScore writes those attributes again when measures are extracted into a
/// new score; an engraved range does the same without rewriting the model.
pub(crate) struct StaffState {
    pub(crate) clef: Option<ClefType>,
    key_fifths: i8,
    time: Option<TimeSig>,
}

pub(crate) fn state_before(score: &Score, staff_index: usize, measure_index: usize) -> StaffState {
    let mut state = StaffState {
        clef: None,
        key_fifths: 0,
        time: None,
    };
    for measure in score.measures.iter().take(measure_index) {
        for segment in &measure.segments {
            for (track, item) in segment.iter_elements() {
                if track.staff().index() != staff_index {
                    continue;
                }
                match item {
                    SegmentItem::Clef(clef) => state.clef = Some(shown_clef(*clef)),
                    SegmentItem::KeySig(key) => state.key_fifths = written_fifths(key),
                    SegmentItem::TimeSig(time) => state.time = Some(time.clone()),
                    _ => {}
                }
            }
        }
    }
    state
}

/// Whether a measure writes the given header at its own start tick.
fn has_header_at_start(
    measure: &scoretk_core::model::Measure,
    staff_index: usize,
    kind: SegmentType,
) -> bool {
    measure.segments.iter().any(|segment| {
        segment.kind == kind
            && segment.tick == measure.start_tick
            && segment
                .iter_elements()
                .any(|(track, _)| track.staff().index() == staff_index)
    })
}

/// Stem direction of one chord, using the same rule as the chord event pass
/// (`stem_up`). The automatic direction depends on the absolute lines, so
/// they are those of the written notes.
#[allow(clippy::too_many_arguments)] // chord, context, two transpositions
pub(crate) fn chord_stem_up(
    chord: &scoretk_core::model::Chord,
    cr: &scoretk_core::model::ChordRest,
    score: &Score,
    bottom: i32,
    tick: i32,
    voice: u32,
    voice_spans: &[(u32, i32, i32)],
    inverse: Option<Transpose>,
    extra: Option<Transpose>,
) -> bool {
    let lines = crate::written_pitch::written_lines(chord, score, bottom, inverse, extra);
    let chord_len = crate::voices::model_ticks(score, cr, 0);
    let multi_voice =
        crate::voices::has_voices(voice_spans.iter().copied(), tick, tick + chord_len);
    // `ChordLayout::computeUp` (`chordlayout.cpp:1595-1605`): with no beam,
    // voices and grace, a moved chord stems toward its own staff.
    if chord.engraving.stem == StemDirection::Auto && !multi_voice && chord.staff_move != 0 {
        return chord.staff_move > 0;
    }
    stem_up(&lines, chord.engraving.stem, multi_voice, voice)
}

/// Next header-content element for padding-table spacing after a header
/// element inside a measure (`paddingtable.cpp:116-160`).
fn next_element_after(
    score: &Score,
    measure: &scoretk_core::model::Measure,
    segment_number: usize,
    staff_index: usize,
) -> NextElement {
    for segment in measure.segments.iter().skip(segment_number + 1) {
        if !segment
            .iter_elements()
            .any(|(track, _)| track.staff().index() == staff_index)
            || crate::invisible_items::hidden_signature_segment(score, segment)
        {
            continue;
        }
        return match segment.kind {
            SegmentType::ChordRest => {
                let has_arpeggio = segment.iter_elements().any(|(track, item)| {
                    track.staff().index() == staff_index
                        && match item {
                            SegmentItem::ChordRest(cr) => match &cr.kind {
                                ChordRestKind::Chord(chord) => {
                                    chord.arpeggio.as_ref().is_some_and(|arpeggio| {
                                        arpeggio.visible && chord.grace.is_none()
                                    })
                                }
                                ChordRestKind::Rest(_) => false,
                            },
                            _ => false,
                        }
                });
                if has_arpeggio {
                    NextElement::Arpeggio
                } else {
                    NextElement::NoteOrRest
                }
            }
            SegmentType::KeySig => NextElement::KeySig,
            SegmentType::TimeSig => NextElement::TimeSig,
            kind if kind.is_clef_type() => NextElement::Clef,
            kind if kind.is_bar_line_type() => NextElement::BarLine,
            _ => NextElement::Other,
        };
    }
    NextElement::Other
}

/// Last chord/rest segment a melisma spans, as `(measure ordinal, segment
/// index)`.
///
/// // Port of `LyricsLayout::createOrRemoveLyricsLine` (`lyricslayout.cpp:
/// 383-504`) and `LyricsLine::doComputeEndElement` (`dom/lyricsline.cpp:
/// 147-156`): `Lyrics::_ticks` points to the beginning of the last spanned
/// segment (`dom/lyrics.h`), and the line includes that segment's duration,
/// so the end element is the last chord/rest of the track at or before
/// `tick + ticks`. A one-tick `TEMP_MELISMA_TICKS` is read as 0 ticks, its
/// own chord (`lyricslayout.cpp:402-403`).
fn melisma_end(
    score: &Score,
    track: Track,
    measure_index: usize,
    segment_number: usize,
    ticks: Fraction,
) -> Option<MelismaEnd> {
    if ticks.is_zero() {
        return None;
    }
    let start = score
        .measures
        .get(measure_index)?
        .segments
        .get(segment_number)?;
    // `TEMP_MELISMA_TICKS` is `Fraction::eps()`, one tick (`dom/lyrics.h:49`).
    let temp = ticks == Fraction::new(1, 1920);
    let end_tick = if temp { start.tick } else { start.tick + ticks };
    let mut last = None;
    'measures: for (position, measure) in score.measures.iter().enumerate().skip(measure_index) {
        let first = if position == measure_index {
            segment_number
        } else {
            0
        };
        for (index, segment) in measure.segments.iter().enumerate().skip(first) {
            if segment.kind != SegmentType::ChordRest {
                continue;
            }
            if segment.tick > end_tick {
                break 'measures;
            }
            if segment.iter_elements().any(|(element, _)| element == track) {
                last = u16::try_from(index)
                    .ok()
                    .map(|index| (measure.number, index));
            }
        }
    }
    last.map(|(measure, segment)| {
        if temp {
            MelismaEnd::Temp(measure, segment)
        } else {
            MelismaEnd::Segment(measure, segment)
        }
    })
}

/// `TDuration::hooks()` (`engraving/dom/durationtype.cpp:205-217`) of a
/// duration written as a whole-note fraction: the number of flags of the
/// largest plain duration that fits in it (`TDuration(const Fraction&)`,
/// `:406-419`, truncates to that duration).
fn tuplet_hooks(len: Fraction) -> u8 {
    if len.numerator() <= 0 {
        return 0;
    }
    // Smallest power of two `p` with 1/p <= len.
    let mut p: i64 = 1;
    while p < 1024 && Fraction::new(1, p) > len {
        p *= 2;
    }
    // The hooks table starts at the eighth: 1/4 has 0 hooks, 1/8 has 1.
    let mut hooks = 0u8;
    let mut q = p;
    while q > 4 {
        hooks += 1;
        q /= 2;
    }
    hooks
}

/// Atom view of one `Tuplet` of the pivot model.
fn tuplet_atom(score: &Score, id: TupletId) -> TupletAtom {
    let tuplet = score.tuplet(id);
    TupletAtom {
        id: id.index(),
        // `Tuplet::ratio()` is `m_ratio`, filled raw by `setNumerator`/
        // `setDenominator` (`dom/tuplet.cpp:626-630`, `types/fraction.h:54-60`);
        // both are read back raw (`dom/tuplet.cpp:590-592`), so 4:4 shows 4.
        ratio_num: tuplet.actual_notes,
        ratio_den: tuplet.normal_notes,
        number_type: tuplet.number_type,
        // `Tuplet::calcHasBracket` only trusts `bracketType` when it is not
        // `AUTO_BRACKET` (`dom/tuplet.cpp:206-209`).
        bracket: tuplet.bracket_explicit.then_some(tuplet.bracket),
        placement: tuplet.placement,
        user_p1: tuplet.user_p1,
        user_p2: tuplet.user_p2,
        autoplace: tuplet.autoplace,
        hooks: tuplet_hooks(tuplet.len),
        first: false,
        last: false,
    }
}

/// Innermost-first chain of the n-olets an event belongs to.
fn tuplet_chain(score: &Score, innermost: Option<TupletId>) -> Vec<TupletAtom> {
    let mut chain = Vec::new();
    let mut current = innermost;
    while let Some(id) = current {
        chain.push(tuplet_atom(score, id));
        current = score.tuplet(id).parent;
    }
    chain
}

/// Marks the first and last atom event of every n-olet chain entry of a staff.
///
/// The page pass works on one system at a time; these marks let it tell a
/// complete n-olet from one that continues on the previous or next system.
fn mark_tuplet_extents(atoms: &mut [MeasureAtom]) {
    // Occurrences of each tuplet id, in engraving order.
    let mut counts: Vec<(usize, usize)> = Vec::new();
    for atom in atoms.iter() {
        for event in &atom.events {
            for tuplet in &event.tuplets {
                match counts.iter_mut().find(|(id, _)| *id == tuplet.id) {
                    Some((_, count)) => *count += 1,
                    None => counts.push((tuplet.id, 1)),
                }
            }
        }
    }
    let mut seen: Vec<(usize, usize)> = Vec::new();
    for atom in atoms.iter_mut() {
        for event in &mut atom.events {
            for tuplet in &mut event.tuplets {
                let total = counts
                    .iter()
                    .find(|(id, _)| *id == tuplet.id)
                    .map_or(1, |(_, count)| *count);
                let position = match seen.iter_mut().find(|(id, _)| *id == tuplet.id) {
                    Some((_, position)) => {
                        *position += 1;
                        *position
                    }
                    None => {
                        seen.push((tuplet.id, 1));
                        1
                    }
                };
                tuplet.first = position == 1;
                tuplet.last = position == total;
            }
        }
    }
}

/// Measure-local ticks (1/1920 whole-note units) at which a lyric syllable
/// breaks a beam on one staff: a chord on any voice of the staff carrying a
/// lyric whose syllabic type breaks beams (`syllable_breaks_beam`).
/// Sorted and deduplicated.
fn own_syllable_start_ticks(measure: &Measure, staff_index: usize) -> Vec<i32> {
    let mut ticks = Vec::new();
    for segment in &measure.segments {
        if segment.kind != SegmentType::ChordRest {
            continue;
        }
        let tick = (segment.tick - measure.start_tick).ticks(1920) as i32;
        for (track, item) in segment.iter_elements() {
            if track.staff().index() != staff_index {
                continue;
            }
            if let SegmentItem::ChordRest(cr) = item {
                if matches!(cr.kind, ChordRestKind::Chord(_))
                    && cr
                        .lyrics
                        .iter()
                        .any(|l| crate::layout::syllable_breaks_beam(l.syllabic))
                {
                    ticks.push(tick);
                }
            }
        }
    }
    ticks.sort_unstable();
    ticks.dedup();
    ticks
}

/// Effective syllable ticks for beam breaking on `staff_index` in `measure`.
/// A staff with syllables of its own keeps them. A staff with none borrows
/// the ticks of the nearest sung staff above it sharing a visible normal
/// bracket (kind 0, `StaffBracket` in `model/part.rs:367`; a bracket starts
/// on its carrier staff and covers `span` staves, as in
/// `decor::bracket_at`): in a two-staff SATB choir the lyrics are usually
/// attached to the upper staff only, and the lower one must still break its
/// beams at the same syllables. A brace (kind 1) never shares ticks, and
/// outside a normal bracket nothing changes.
fn syllable_start_ticks(score: &Score, measure: &Measure, staff_index: usize) -> Vec<i32> {
    let own = own_syllable_start_ticks(measure, staff_index);
    if !own.is_empty() {
        return own;
    }
    for donor in (0..staff_index).rev() {
        let shares_bracket = score.staves.iter().enumerate().any(|(start, staff)| {
            staff.brackets.iter().any(|bracket| {
                bracket.visible
                    && bracket.kind == 0
                    && start <= donor
                    && donor < start + bracket.span
                    && start <= staff_index
                    && staff_index < start + bracket.span
            })
        });
        if shares_bracket {
            let ticks = own_syllable_start_ticks(measure, donor);
            if !ticks.is_empty() {
                return ticks;
            }
        }
    }
    own
}

/// Computes the measure atoms of the given staff. `range` selects a half-open
/// slice of `Score::measures`; the atoms keep their source ordinals, numbers
/// and note identities so they still join the playback time map.
#[allow(clippy::too_many_arguments)]
fn compute_staff(
    score: &Score,
    staff_index: usize,
    extra: Option<Transpose>,
    metrics: TextMetrics,
    range: Option<crate::options::MeasureRange>,
    ignore_encoded_breaks: bool,
    syllabic_beams: bool,
    begin_bar: bool,
) -> Vec<MeasureAtom> {
    let staff = &score.staves[staff_index];
    // Groups MuseScore itself builds when `<createMultiMeasureRests>` is on;
    // the explicit `<multiMeasureRest>` markers of the file (kept on
    // `Measure::multi_measure_rest` by the reader) take precedence below.
    let derived_mmrests = scoretk_core::model::derived_mmrest_runs(score);
    let first_index = range.map_or(0, |range| range.start.min(score.measures.len()));
    let inherited = range
        .filter(|range| range.start > 0 && !range.is_empty())
        .map(|range| {
            // Port of MuseScore's extract: the attributes in force before the
            // first copied measure open the new score.
            state_before(score, staff_index, range.start.min(score.measures.len()))
        });
    let mut clef = initial_clef(score, staff_index, first_index)
        .or_else(|| inherited.as_ref().and_then(|state| state.clef))
        .or_else(|| {
            let clef = shown_clef(staff.default_clef);
            (clef != ClefType::Invalid).then_some(clef)
        })
        .unwrap_or(ClefType::G);
    let mut bottom = bottom_line_note(clef);
    // A transposition moves the tonic like any note (`transposeTpc`,
    // `transpose.cpp:718-741`). One fifth is seven semitones and four letter
    // steps, so `fifths = 7 * chromatic - 12 * diatonic`; the key then moves
    // by the same interval as the notes, consistent with their spelling. The
    // interval is chosen to keep the resulting key simple, so the shift
    // itself may exceed seven fifths: only the resulting key is clamped,
    // when it cannot be written with seven accidentals.
    let key_shift = extra.map_or(0, |interval| {
        7 * interval.chromatic - 12 * interval.diatonic
    });
    let mut key_fifths = inherited.as_ref().map_or(0, |state| {
        (i32::from(state.key_fifths) + key_shift).clamp(-7, 7) as i8
    });
    // The key already in force is not a change: no cancellation naturals.
    let mut prev_fifths = key_fifths;
    let key_rule = Rule::from_style(&score.engraving.style);
    // MuseScore engraves the written pitch by default (`concertPitch` false):
    // transpose the concert pitch of the pivot model by the inverse of the
    // instrument's transposition (`engraving/dom/transpose.cpp`). The
    // interval follows the instrument in force at each segment's tick
    // (`Note::transposition`, `note.cpp:1604-1610`).
    // // Port of `horizontalspacing.cpp:1224` and `:1193-1197`: the distance
    // from a bar line to the first chord is `barNoteDistance` (the style
    // value, e.g. 0.6 sp in 3.x files with an explicit
    // `<barNoteDistance>`). The 0.1 sp minimum padding is a floor applied to
    // every shape distance (`padding = std::max(padding, absoluteMinPadding)`,
    // `:1244`), never added to the style value: adding it widened every
    // measure by 0.2 sp.
    let style = &score.engraving.style;
    let strokes = Strokes::from_style(style);
    // Trill cue notes (`Ornament::showCueNote`, `dom/ornament.cpp:242-249`):
    // only a drawn trill line whose start chord is on this staff, with a cue
    // chord read from the file, contributes one.
    let trill_cues: Vec<(Fraction, u8, TrillCueNote)> = score
        .spanners
        .iter()
        .filter_map(|spanner| {
            if !spanner.visible
                || spanner.kind != SpannerType::Trill
                || spanner.start.track.staff().index() != staff_index
            {
                return None;
            }
            let SpannerNotation::Trill(trill) = spanner.notation.as_ref()? else {
                return None;
            };
            if !crate::lines::trill_drawn(trill.kind)
                || !trill.shows_cue_note(style.trill_always_show_cue_note)
            {
                return None;
            }
            let cue = trill.ornament.as_ref()?.cue_note.clone()?;
            Some((spanner.start.tick, spanner.start.track.voice(), cue))
        })
        .collect();
    let header_style = HeaderStyle::from_style(style);
    let bar_note_distance = (style.bar_note_distance_sp * SP as f64) as i32;
    let note_bar_distance = (style.note_bar_distance_sp * SP as f64) as i32;
    let bar_accidental_distance = (style.bar_accidental_distance_sp * SP as f64) as i32;
    let bracketed_accidental_padding = (style.bracketed_accidental_padding_sp * SP as f64) as i32;
    let start_repeat_style = crate::start_repeat::StartRepeatStyle::from_style(style);
    let bar_style = crate::bar_style::BarStyle::from_style(style);
    // Beam groups in force for this staff. MuseScore's `Staff::group(tick)`
    // selects them per time-signature segment (`groups.cpp:107-162`); a
    // page-local atom keeps the effective beam mode of each event instead.
    let initial_time = inherited
        .as_ref()
        .and_then(|state| state.time.as_ref())
        .or_else(|| {
            score.measures.iter().find_map(|measure| {
                measure.segments.iter().find_map(|segment| {
                    segment.iter_elements().find_map(|(_, item)| match item {
                        SegmentItem::TimeSig(time) => Some(time),
                        _ => None,
                    })
                })
            })
        });
    let mut groups = initial_time
        .map(BeamGroups::from_time_sig)
        .unwrap_or_default();
    // `Groups::actualBeamMode` only applies its beat subdivision when the
    // time signature has a denominator of 4 (`groups.cpp:173, 230`).
    let mut time_denominator =
        initial_time.map_or(4, |time| u8::try_from(time.denominator).unwrap_or(4));
    let mut atoms = Vec::with_capacity(score.measures.len());
    // Last lyric shape of each verse in the current system, in absolute
    // system coordinates. `HorizontalSpacing` spaces a system's segments
    // together (`horizontalspacing.cpp:47-89`), so the demand does not stop
    // at a measure boundary; it is dropped when the system ends.
    let mut prev_lyrics: alloc::vec::Vec<Option<(i32, i32, LyricsSyllabic, u16)>> =
        alloc::vec::Vec::new();
    // Harmony shapes also reach across measure boundaries: a label on the
    // first chord of a measure must clear the last one of the previous measure
    // (`horizontalspacing.cpp:47-89` works on a whole system).
    let mut last_text: [(i32, i32); 3] = [(0, 0); 3];
    // Measure and segment of the last chord symbol, to reserve its distance
    // across the spans that separate it from the next one.
    let mut last_harmony: Option<(usize, u16)> = None;
    let mut system_x = 0;
    // The imported model can repeat the same `<attributes>` in every measure
    // of a silent staff. MuseScore only draws a clef, key and time signature
    // at system starts (`with_system_header`) and when they actually change;
    // remembering the value in force suppresses those redundant atoms without
    // hiding a real change.
    let mut time_in_force: Option<(u8, u8, TimeSigType)> = None;
    // Stable identity of every drawn note of this staff, for the tie and slur
    // pass at the end (`curves::attach`).
    let mut note_places: Vec<NotePlace> = Vec::new();

    // Indices in the full `Score::measures`; the vector is compacted only for
    // the engraving pass, never for the stable ids or the displayed numbering.
    let indices: alloc::vec::Vec<usize> = match range {
        Some(range) if !range.is_empty() => {
            (range.start.min(score.measures.len())..range.end.min(score.measures.len())).collect()
        }
        _ => (0..score.measures.len()).collect(),
    };
    // `MeasureLayout::adjustMeasureNo` (`rendering/score/measurelayout.cpp:
    // 1189-1203`): `measureNo += noOffset`; record it as `Measure::no()`; a
    // measure excluded from numbering (irregular/anacrusis) does not consume
    // the next number; a section break with `startWithMeasureOne` resets the
    // counter to 0. The pivot model stores the break on the following
    // measure (`section_break_before` / `section_keeps_numbering`), so the
    // reset happens before that measure's offset is added.
    let numbering: Vec<i32> = {
        let mut current = 0i32;
        score
            .measures
            .iter()
            .map(|measure| {
                if measure.section_break_before && !measure.section_keeps_numbering {
                    current = 0;
                }
                current = current.saturating_add(measure.number_offset);
                let number = current;
                if !measure.exclude_from_numbering {
                    current = current.saturating_add(1);
                }
                number
            })
            .collect()
    };
    let mut position = 0;
    while let Some(&measure_index) = indices.get(position) {
        let measure = &score.measures[measure_index];
        let ordinal = measure_index;
        let repeat_one_bar =
            crate::measure_repeat::is_one_bar_repeat(score, measure_index, staff_index);
        let mut repeat_placed = false;
        // `writeMeasureTracks` ranks the `ChordRest`s of each voice including
        // rests. The rank is the one embedded in every stable note id.
        let mut chord_ranks = [0usize; 4];
        // A `<multiMeasureRest>N</multiMeasureRest>` folds N source measures
        // into one displayed measure (`measurelayout.cpp:194-524`). It never
        // reaches past the end of the engraved range. The file's marker wins;
        // otherwise the rules of `createMultiMeasureRestsIfNeed`
        // (`measurelayout.cpp:855-901`) may produce a deduced group.
        let mmrest_count = measure
            .multi_measure_rest
            .filter(|&count| count > 0)
            .or_else(|| derived_mmrests.get(measure_index).copied().flatten());
        let mm_count = usize::from(mmrest_count.unwrap_or(1).max(1)).min(indices.len() - position);
        // A one-measure MMRest is only drawn as such when the style asks for
        // multi-measure rests, `minEmptyMeasures` admits one measure, and the
        // measure really holds nothing but a rest (`validMMRestMeasure`,
        // `measurelayout.cpp:580-641`). Otherwise an ordinary measure must
        // never show the number "1".
        let mm_rest_one = mmrest_count == Some(1)
            && style.create_multi_measure_rests
            && style.min_empty_measures <= 1
            && scoretk_core::model::valid_mmrest_measure(score, measure_index);
        // The MMRest takes the breaks of its last underlying measure only
        // (`MeasureLayout::createMMRest`, `measurelayout.cpp:235-236`:
        // `mmrMeasure->setPageBreak(lastMeasure->pageBreak());
        //  mmrMeasure->setLineBreak(lastMeasure->lineBreak());`). A break on an
        // intermediate folded measure disappears with it.
        let last = &score.measures[indices[position + mm_count - 1]];
        let mut line_break = last.line_break;
        let page_break = last.page_break;
        if page_break {
            line_break = true;
        }
        // `MeasureBase::sectionBreak()` is a break at the end of the measure;
        // the pivot model records it as `section_break_before` on the measure
        // that follows. Like `createMMRest` (`measurelayout.cpp:277`), an
        // MMRest keeps the break of its last underlying measure, so a section
        // after the folded group belongs to the measure following that last
        // one.
        let section_break = indices
            .get(position + mm_count)
            .is_some_and(|&next| score.measures[next].section_break_before);
        // `MeasureLayout::createMMRest` (`measurelayout.cpp:277-301`): a clef
        // at the end of the last underlying measure is copied onto the MMRest
        // end, where it is drawn and stays in force.
        let mm_end_clef = if mm_count > 1 {
            last.segments
                .iter()
                .filter(|segment| segment.tick == last.end_tick() && segment.kind.is_clef_type())
                .flat_map(|segment| segment.iter_elements())
                .filter(|(track, _)| track.staff().index() == staff_index)
                .find_map(|(_, item)| match item {
                    SegmentItem::Clef(clef) => Some(shown_clef(*clef)),
                    _ => None,
                })
        } else {
            None
        };
        position += mm_count;
        let mm_stretch = if mm_count > 1 {
            let (numerator, denominator) = crate::mmrest_timesig::in_force(
                &score.measures[..=measure_index],
                measure.nominal_len,
            );
            mmrest_stretch(
                mm_count as u16,
                numerator,
                denominator,
                style.measure_spacing,
            )
        } else {
            0
        };
        let measure_origin = system_x;
        // Last chord symbol of *this* measure, in measure-local coordinates.
        // `last_text[1]` also carries the previous measure's label across a
        // real system break, so it cannot answer "does this label cross this
        // measure's bar line?".
        let mut measure_harmony: Option<(i32, i32)> = None;
        let first = atoms.is_empty();
        // Spans of the elements `Measure::hasVoices` sees (`crate::voices`),
        // consulted by `chordlayout.cpp:1584`: stems follow the track parity
        // only while a voice other than the first sounds.
        let mut voice_spans: alloc::vec::Vec<(u32, i32, i32)> = alloc::vec::Vec::new();
        for segment in &measure.segments {
            let start = (segment.tick - measure.start_tick).ticks(1920) as i32;
            for (track, item) in segment.iter_elements() {
                if track.staff().index() != staff_index {
                    continue;
                }
                if let SegmentItem::ChordRest(cr) = item {
                    if crate::voices::counts(score, cr) {
                        let measure_ticks = measure.len.ticks(1920) as i32;
                        let len = crate::voices::model_ticks(score, cr, measure_ticks);
                        voice_spans.push((u32::from(track.voice()), start, start + len));
                    }
                }
            }
        }
        // The first chord's shape reaches to the left when a head is mirrored
        // there, which only a down stem does (`crate::seconds`);
        // `barNoteDistance` is measured to that head.
        let first_seconds = if repeat_one_bar {
            0
        } else {
            measure
                .segments
                .iter()
                .find(|segment| segment.kind == SegmentType::ChordRest)
                .and_then(|segment| {
                    segment
                        .iter_elements()
                        .filter(|(track, _)| track.staff().index() == staff_index)
                        .find_map(|(track, item)| match item {
                            SegmentItem::ChordRest(cr) => match &cr.kind {
                                ChordRestKind::Chord(chord) => {
                                    Some((chord, cr, segment.tick, track.voice()))
                                }
                                _ => None,
                            },
                            _ => None,
                        })
                })
                .map_or(0, |(chord, cr, tick, voice)| {
                    let inverse = crate::written_pitch::staff_inverse(score, staff_index, tick);
                    let up = chord_stem_up(
                        chord,
                        cr,
                        score,
                        bottom,
                        (tick - measure.start_tick).ticks(1920) as i32,
                        u32::from(voice),
                        &voice_spans,
                        inverse,
                        extra,
                    );
                    let notes = note_atoms(
                        chord,
                        score,
                        cr.duration.kind,
                        bottom,
                        inverse,
                        extra,
                        None,
                        up,
                        NoteIdentity::default(),
                    );
                    if !has_seconds(&notes) {
                        return 0;
                    }
                    crate::seconds::extents(&notes, up, 1024, strokes).0
                })
        };
        // A repeat bar sitting at this measure's left edge (a start repeat
        // drawn as the previous measure's end bar, or an end repeat carried
        // over from the previous measure) is wider than a thin bar: the first
        // symbol must clear its full ink extent, not just `bar_note_distance`.
        let prev_end_bar = atoms
            .last()
            .map(|atom: &MeasureAtom| atom.end_bar)
            .unwrap_or(BarCode(0));
        let origin_repeat_code = if measure.start_bar_line.is_repeat_start() {
            Some(bar_code(measure.start_bar_line).0)
        } else if prev_end_bar.0 == 5 || prev_end_bar.0 == 6 {
            Some(prev_end_bar.0)
        } else {
            None
        };
        let mut x = if first {
            bar_note_distance.max(SYSTEM_HEADER_MIN_START)
        } else {
            bar_note_distance
        };
        // A start repeat drawn over the previous plain end bar line belongs
        // to this measure; a repeat closing the previous one does not.
        if origin_repeat_code == Some(4) && !first && prev_end_bar.0 == 1 {
            x = crate::barline_width::width(BarCode(4), &bar_style) + bar_note_distance;
        }
        x += first_seconds;
        let mut events = Vec::new();
        let mut repeat_anchor = 0i32;
        let mut spring = 0;
        let mut has_clef = false;
        let mut has_key = false;
        let mut has_time = false;
        // Printed-accidental state of this measure for a transposed render:
        // it reads the very key drawn above (`key_fifths`, updated by the
        // KeySig segments below) and records each sign as it is printed.
        let mut accidental_state = AccidentalState::new(key_fifths);
        // Last header element placed before the first chord/rest:
        // `(right ink edge, is_time_signature, is_key_signature)`.
        let mut header_state: Option<(i32, bool, bool)> = None;
        // Padding already counted after a header up to the chord origin;
        // an arpeggio needs padding to its own left edge plus its extent
        // (`paddingtable.cpp:116-160`).
        let mut header_arpeggio_delta: Option<i32> = None;
        if first {
            // // Port of `horizontalspacing.cpp:1199-1207`
            // (`getFirstSegmentXPos`): the header clef starts at
            // `clefLeftMargin`; its width and `clefKeyRightMargin` determine
            // where the key signature segment can start.
            let name = clef_name(clef);
            let clef_x =
                header_style.clef_left_margin + if begin_bar { header_style.bar_width } else { 0 };
            events.push(Atom::at_segment(
                clef_x,
                AtomKind::Clef {
                    name,
                    clef,
                    small: false,
                },
                0,
            ));
            let clef_right = clef_x + glyph_width(name);
            x = clef_right + header_style.clef_key_distance;
            repeat_anchor = repeat_anchor.max(clef_right);
            has_clef = true;
            header_state = Some((clef_right, false, false));
            // An extracted range starts with the key and time signature in
            // force before it when the first measure does not write them
            // again. // Port of MuseScore's "new score from selection", which
            // copies the effective attributes into measure 1 of the excerpt.
            if let Some(state) = inherited.as_ref() {
                if !has_header_at_start(measure, staff_index, SegmentType::KeySig) {
                    let fifths = key_fifths;
                    if fifths != 0 {
                        let key_x = header_state.map_or(x, |(right, is_time, is_key)| {
                            if is_key {
                                right + SP
                            } else if is_time {
                                right + header_style.key_timesig_distance
                            } else {
                                right + header_style.clef_key_distance
                            }
                        });
                        events.push(Atom::at_segment(
                            key_x,
                            AtomKind::KeySig {
                                fifths,
                                prev_fifths: fifths,
                                naturals: KeyNaturals::NONE,
                                clef,
                            },
                            0,
                        ));
                        let key_width =
                            header_style.key_width(fifths, fifths, KeyNaturals::NONE, clef);
                        repeat_anchor = repeat_anchor.max(key_x + key_width);
                        x = key_x + key_width;
                        header_state = Some((x, false, true));
                    }
                }
                if !has_header_at_start(measure, staff_index, SegmentType::TimeSig) {
                    if let Some(time) = state.time.as_ref() {
                        let numerator = u8::try_from(time.numerator).unwrap_or(4);
                        let denominator = u8::try_from(time.denominator).unwrap_or(4);
                        let time_x = header_state.map_or(x, |(right, is_time, is_key)| {
                            if is_time {
                                right + SP
                            } else if is_key {
                                right + header_style.key_timesig_distance
                            } else {
                                right + header_style.clef_timesig_distance
                            }
                        });
                        events.push(Atom::at_segment(
                            time_x,
                            AtomKind::TimeSig {
                                numerator,
                                denominator,
                                time_type: time.kind,
                            },
                            0,
                        ));
                        time_in_force = Some((numerator, denominator, time.kind));
                        let width =
                            header_layout::time_sig_width(time.kind, numerator, denominator);
                        repeat_anchor = repeat_anchor.max(time_x + width);
                        x = time_x + width;
                        header_state = Some((x, true, false));
                    }
                }
            }
        }
        // `Groups::actualBeamMode` scans the whole measure on the chord's
        // track for its beat subdivision (`groups.cpp:181-192`): the shortest
        // `TDuration` of each beat. Keep one such table per voice of this
        // staff, indexed by beat (480 ticks per quarter).
        let mut beat_subdivisions: BeatSubdivisions = alloc::vec::Vec::new();
        for segment in &measure.segments {
            let start = (segment.tick - measure.start_tick).ticks(1920) as i32;
            for (track, item) in segment.iter_elements() {
                if track.staff().index() != staff_index {
                    continue;
                }
                if let SegmentItem::ChordRest(cr) = item {
                    let voice = track.voice() as u32;
                    if time_denominator == 4 && segment.kind == SegmentType::ChordRest {
                        let beat = (start / 480).max(0) as usize;
                        let beats = match beat_subdivisions
                            .iter_mut()
                            .find(|(track_voice, _)| *track_voice == voice)
                        {
                            Some((_, beats)) => beats,
                            None => {
                                beat_subdivisions.push((voice, alloc::vec::Vec::new()));
                                &mut beat_subdivisions.last_mut().unwrap().1
                            }
                        };
                        if beats.len() <= beat {
                            beats.resize(beat + 1, None);
                        }
                        let value = (duration_code(cr.duration.kind), cr.duration.dots);
                        beats[beat] = Some(match beats[beat] {
                            Some(minimum) => shorter_duration(minimum, value),
                            None => value,
                        });
                    }
                }
            }
        }
        // Harmony/tempo shapes are measured but kept off (§9.23), except for
        // chord symbols: `paddingtable.cpp:184` gives Harmony/Harmony a
        // `harmonyHarmonyDistance` gap at every text size. Lyrics use the
        // pairwise shape spacing below instead.
        let mut text_extra = 0;
        let last_cr_segment = measure
            .segments
            .iter()
            .rposition(|segment| segment.kind == SegmentType::ChordRest);
        let mut segment_bases = Vec::with_capacity(measure.segments.len());
        let mut segment_minima = Vec::with_capacity(measure.segments.len());
        let mut segment_stretch = Vec::with_capacity(measure.segments.len());
        let mut segment_text_minima = Vec::with_capacity(measure.segments.len());
        let mut timing = crate::timetick::SegmentTiming::default();
        let boundaries = crate::timetick::measure_boundaries(score, measure);
        // Previous chord/rest of each voice in this measure: `baseBeamMode`
        // compares its duration with the current one (`groups.cpp:107-125`).
        let mut prev_beam: alloc::vec::Vec<(u32, i32)> = alloc::vec::Vec::new();
        let mut mid_bars: Vec<(u16, BarCode, crate::barline_types::BarSpan)> = Vec::new();
        let mut directions: Vec<DirectionAtom> = Vec::new();
        // A `SegmentType::BarLine` that closes the measure (no following
        // chord/rest) replaces the measure's end bar line instead of being
        // drawn beside it (`measurelayout.cpp:1552-1583`, `tdraw.cpp:706-900`):
        // MuseScore does not duplicate the two bars.
        let mut closing_bar: Option<(BarCode, crate::barline_types::BarSpan)> = None;
        let mut pending_right: Option<PendingRightAligned> = None;
        let mut pending_end_clef: Option<PendingEndRightAligned> = None;
        let mut pending_end_breath: Option<PendingEndRightAligned> = None;

        // // Port of `layout::beamed_flags` (`beam_groups`,
        // `beamlayout.cpp:622-809`): determine, per voice and per segment,
        // which chord/rest events end up in a beam group of at least two
        // chords. Used below to decide whether a traditional flag (and its
        // width) is drawn, so the atom pass and the page pass agree.
        #[allow(clippy::type_complexity)]
        let mut per_track_events: alloc::vec::Vec<
            alloc::vec::Vec<(u8, BeamMode, bool, usize, bool, bool)>,
        > = (0..4).map(|_| alloc::vec::Vec::new()).collect();
        let mut per_track_segments: alloc::vec::Vec<alloc::vec::Vec<usize>> =
            (0..4).map(|_| alloc::vec::Vec::new()).collect();
        // `beamed_flags` must see the same modes as the page's `plan_beams`:
        // the *effective* mode (`beam_mode_for`, `Groups::actualBeamMode`),
        // not the model's raw `<Beam>`. An `Auto` eighth in the middle of a
        // group is `Mid` and only the first one is `Begin`; with the raw
        // `Auto`, a flag drawn by the page after a `Begin` chord was counted
        // as beamed and its width was not reserved.
        let mut prev_beam_pre: alloc::vec::Vec<(u32, i32)> = alloc::vec::Vec::new();
        // Collect the syllable-start ticks once: a syllable on any voice
        // breaks beams for all voices on the staff (LilyPond
        // auto-beam-engraver.cc). A staff with no lyric in this measure
        // borrows the ticks of the nearest sung staff above it inside the
        // same normal bracket (`syllable_start_ticks`).
        let staff_syll_start_ticks: alloc::vec::Vec<i32> = if syllabic_beams {
            syllable_start_ticks(score, measure, staff_index)
        } else {
            alloc::vec::Vec::new()
        };
        for (segment_number, segment) in measure.segments.iter().enumerate() {
            if segment.kind != SegmentType::ChordRest {
                continue;
            }
            let tick = (segment.tick - measure.start_tick).ticks(1920) as i32;
            for (track, item) in segment.iter_elements() {
                if track.staff().index() != staff_index {
                    continue;
                }
                if let SegmentItem::ChordRest(cr) = item {
                    let voice = track.voice() as usize;
                    if voice >= 4 {
                        continue;
                    }
                    let duration = duration_code(cr.duration.kind);
                    let beams = duration.saturating_sub(4);
                    let is_rest = matches!(cr.kind, ChordRestKind::Rest(_));
                    let prev = prev_beam_pre
                        .iter()
                        .rev()
                        .find(|(track_voice, _)| *track_voice == track.voice() as u32)
                        .map_or(0, |&(_, ticks)| ticks);
                    let beats = beat_subdivisions
                        .iter()
                        .find(|(track_voice, _)| *track_voice == track.voice() as u32)
                        .map_or(&[][..], |(_, beats)| beats.as_slice());
                    let minimum = subdivision_min(time_denominator, tick, beats);
                    let mode = beam_mode_for(
                        cr.engraving.beam_mode,
                        is_rest,
                        (duration, cr.duration.dots),
                        tick,
                        prev,
                        &groups,
                        minimum,
                    );
                    prev_beam_pre.push((
                        track.voice() as u32,
                        duration_ticks(duration, cr.duration.dots),
                    ));
                    // Any lyric syllable (Begin/Middle/End/Single) breaks beams
                    // on sung staves by default, including an explicit beam
                    // (LilyPond auto-beam-engraver.cc, `lyrics_.size() == 1`).
                    // Only a note with no lyric (melisma) keeps the grouping.
                    let syllabic_break = syllabic_beams
                        && !is_rest
                        && staff_syll_start_ticks.binary_search(&tick).is_ok();
                    per_track_events[voice].push((
                        beams,
                        mode,
                        cr.engraving.beam_start,
                        measure.number,
                        is_rest,
                        syllabic_break,
                    ));
                    per_track_segments[voice].push(segment_number);
                }
            }
        }
        let mut beamed_for_segment: alloc::vec::Vec<alloc::vec::Vec<bool>> = (0..4)
            .map(|_| alloc::vec![false; measure.segments.len()])
            .collect();
        for voice in 0..4usize {
            let flags = crate::layout::beamed_flags(&per_track_events[voice]);
            for (index, &segment_number) in per_track_segments[voice].iter().enumerate() {
                if let Some(flag) = flags.get(index) {
                    beamed_for_segment[voice][segment_number] = *flag;
                }
            }
        }
        let beam_ups = crate::beam_up::explicit_directions(
            measure,
            staff_index,
            &per_track_events,
            &per_track_segments,
        );
        // `ChordLayout::computeUpBeamCase` (`chordlayout.cpp:1276-1279`) and
        // `ChordRest::isBelowCrossBeam` (`chordrest.cpp:1297-1299`): a
        // cross-staff beam gives each chord its side of the beam before
        // spacing (its shape and `computeCrossBeamSpacing` read `up()`).
        // Groups without any move keep the existing per-chord rule so files
        // without cross-staff beams are untouched.
        let moved_ups: alloc::vec::Vec<alloc::vec::Vec<Option<bool>>> = (0..4)
            .map(|voice| {
                let mut ups = alloc::vec![None; measure.segments.len()];
                for group in crate::layout::beamed_index_groups(&per_track_events[voice]) {
                    let mut members: Vec<(usize, i8)> = Vec::new();
                    for &event_index in &group {
                        let Some(&segment_number) = per_track_segments[voice].get(event_index)
                        else {
                            continue;
                        };
                        let Some(segment) = measure.segments.get(segment_number) else {
                            continue;
                        };
                        let Some(cr) = segment.iter_elements().find_map(|(track, item)| {
                            if track.staff().index() == staff_index
                                && usize::from(track.voice()) == voice
                            {
                                match item {
                                    SegmentItem::ChordRest(cr) => Some(cr),
                                    _ => None,
                                }
                            } else {
                                None
                            }
                        }) else {
                            continue;
                        };
                        if let ChordRestKind::Chord(chord) = &cr.kind {
                            members.push((segment_number, chord.staff_move));
                        }
                    }
                    if members.is_empty() || members.iter().all(|&(_, m)| m == 0) {
                        continue;
                    }
                    let min = members.iter().map(|&(_, m)| m).min().unwrap_or(0);
                    let max = members.iter().map(|&(_, m)| m).max().unwrap_or(0);
                    if let Some(cross) = crate::cross_staff::cross_index_bounds(min, max) {
                        for &(segment_number, staff_move) in &members {
                            ups[segment_number] =
                                Some(crate::cross_staff::cross_beam_chord_up(staff_move, cross));
                        }
                    } else {
                        let first_segment = group.first().and_then(|&event_index| {
                            per_track_segments[voice].get(event_index).copied()
                        });
                        let explicit = first_segment
                            .and_then(|segment_number| measure.segments.get(segment_number))
                            .and_then(|segment| {
                                segment.iter_elements().find_map(|(track, item)| {
                                    if track.staff().index() == staff_index
                                        && usize::from(track.voice()) == voice
                                    {
                                        match item {
                                            SegmentItem::ChordRest(cr) => cr
                                                .engraving
                                                .beam_direction
                                                .map(|d| d == StemDirection::Up),
                                            _ => None,
                                        }
                                    } else {
                                        None
                                    }
                                })
                            });
                        if let Some(up) = crate::cross_staff::beam_up_for_moved(min, max, explicit)
                        {
                            for &(segment_number, _) in &members {
                                ups[segment_number] = Some(up);
                            }
                        }
                    }
                }
                ups
            })
            .collect();

        let mut seen_chordrest = false;
        // Last placed shape of each voice on this staff, for
        // `HorizontalSpacing::spaceAgainstPreviousSegments`
        // (`horizontalspacing.cpp:343-417`): `(voice, x, right edge,
        // is_rest, note lines)`. A minimum distance is enforced between two
        // *existing* shapes, never inside a segment that has nothing on this
        // staff in the neighbouring segment.
        let mut last_cr_shapes: Vec<(u32, u16, i32, i32, bool, Vec<i32>)> = Vec::new();
        // Cue note shapes of the last chord/rest segment, for spacing the
        // following segment (`Segment::addArticulationsToShape`,
        // `dom/segment.cpp:2741-2756`).
        let mut last_cue_shapes: Vec<(u16, i32, Vec<crate::trill_cue_note::Shape>)> = Vec::new();
        // Shape left edge of the previous chord/rest segment of this measure
        // (`chordlayout.cpp:2728-2758`), to keep the chord-origin cursor in
        // step with our ink-left coordinates.
        let mut previous_chordrest_shape_left: Option<i32> = None;
        let mut current_segment_shape_left = 0i32;
        let segment_shape_left =
            |segment: &scoretk_core::model::Segment, segment_number: usize, bottom: i32| -> i32 {
                let mut left = i32::MAX;
                for (track, item) in segment.iter_elements() {
                    if track.staff().index() != staff_index {
                        continue;
                    }
                    let SegmentItem::ChordRest(cr) = item else {
                        continue;
                    };
                    let ChordRestKind::Chord(chord) = &cr.kind else {
                        continue;
                    };
                    let inverse =
                        crate::written_pitch::staff_inverse(score, staff_index, segment.tick);
                    let tick = (segment.tick - measure.start_tick).ticks(1920) as i32;
                    let up = moved_ups
                        .get(track.voice() as usize)
                        .and_then(|ups| ups.get(segment_number).copied().flatten())
                        .or_else(|| {
                            beam_ups
                                .get(track.voice() as usize)
                                .and_then(|ups| ups.get(segment_number).copied().flatten())
                        })
                        .unwrap_or_else(|| {
                            chord_stem_up(
                                chord,
                                cr,
                                score,
                                bottom,
                                tick,
                                u32::from(track.voice()),
                                &voice_spans,
                                inverse,
                                extra,
                            )
                        });
                    for id in &chord.notes {
                        let Some(note) = score.notes.get(id.index()) else {
                            continue;
                        };
                        let name = crate::notehead::head_name(
                            note.head,
                            &note.head_group,
                            cr.duration.kind,
                            up,
                        );
                        left = left.min(head_shape_left(name, up));
                    }
                }
                if left == i32::MAX {
                    0
                } else {
                    left
                }
            };
        // The same, height by height: `(voice, segment, x, boxes)`.
        let mut last_parts: Vec<(u32, u16, i32, Vec<crate::side_shapes::Part>)> = Vec::new();
        // Clef in force at the measure start, which is what a system header
        // generated on this measure must draw; a later change in the measure
        // (or at an MMRest end) updates the running clef, not this one.
        let clef_at_start = clef;
        let mut start_key = None;
        let mut start_time = None;
        let mut end_clef = None;
        // State before a key signature standing at the measure start, used to
        // record where the first chord/rest of a start-repeat measure would
        // stand without that key signature.
        let mut keyless_repeat: Option<(u16, i32, i32)> = None;
        let mut start_repeat_chord_x = None;
        // Whether a bar line (the measure's start or a mid-measure one) is
        // what the next grace notes of this staff face.
        let mut follows_bar_line = true;
        let measure_ticks_all = measure.len.ticks(1920) as i32;
        // Copied content of a one-bar repeat lives on its repeating staff in
        // the pivot model (`read/measure_repeat.rs:80-102`), whereas MuseScore
        // has only the `MeasureRepeat` sign on the first segment. Ignore those
        // copied ChordRest segments in spacing for every staff, otherwise a
        // rhythmic staff beside a repeat sees them as extra duration boundaries
        // (`Segment::ticks`, `dom/measure.cpp:3423-3429`).
        let ghost_flags: Vec<bool> = measure
            .segments
            .iter()
            .map(|segment| {
                if segment.kind != SegmentType::ChordRest {
                    return false;
                }
                // A segment whose only chord/rest elements are the copied
                // content of a one-bar repeat staff does not exist in
                // MuseScore: the repeat sign replaces that content on the
                // first segment only. Its copied annotations go with it.
                for annotation in &segment.annotations {
                    if !crate::measure_repeat::is_one_bar_repeat(
                        score,
                        measure_index,
                        annotation.track.staff().index(),
                    ) {
                        return false;
                    }
                }
                let mut copied = false;
                for (track, item) in segment.iter_elements() {
                    match item {
                        SegmentItem::ChordRest(_)
                            if crate::measure_repeat::is_one_bar_repeat(
                                score,
                                measure_index,
                                track.staff().index(),
                            ) =>
                        {
                            copied = true;
                        }
                        _ => return false,
                    }
                }
                copied
            })
            .collect();
        let staff_shown = |track: Track| {
            score
                .staves
                .get(track.staff().index())
                .is_none_or(|staff| staff.visible)
        };
        // `Segment::shortestChordRest` (`dom/segment.cpp:2905-2922`, see
        // `crate::inactive_segments`): the shortest counted chord/rest of a
        // segment, as an exact fraction of a whole note; gap rests and
        // invisible elements under a voice 2..4 are skipped. Copied one-bar
        // repeat content is model-only and ignored.
        let shortest_in = |segment: &scoretk_core::model::Segment| -> (Fraction, bool) {
            crate::inactive_segments::shortest_chord_rest_fraction(
                score,
                measure,
                segment,
                measure.len,
                |track| {
                    crate::measure_repeat::is_one_bar_repeat(
                        score,
                        measure_index,
                        track.staff().index(),
                    )
                },
            )
        };
        let first_cr_info =
            crate::min_measure_width::first_cr(score, measure, staff_index, &ghost_flags, first);
        // An empty first chord/rest shape (an invisible or gap rest) has no
        // shape to fall `barNoteDistance` / `barAccidentalDistance` after the
        // previous bar line: `minHorizontalDistance` with an empty shape is
        // zero (`horizontalspacing.cpp:1216-1276`), so the segment stays at
        // the previous end bar line's x, before this measure's origin.
        if !first
            && !repeat_one_bar
            && first_cr_info.shape_empty
            && !first_cr_info.active_header_before
            && !measure.start_bar_line.is_repeat_start()
        {
            let previous_bar = if prev_end_bar.0 == 0 {
                0
            } else {
                crate::barline_width::width(prev_end_bar, &bar_style)
            };
            x = -previous_bar;
        }
        for (segment_number, segment) in measure.segments.iter().enumerate() {
            let seg = segment_number as u16;
            // Whether the previous boundary of this segment was a system
            // header (time or key signature) rather than a bar line:
            // `needsHeaderSpacingExceptions` (`horizontalspacing.cpp:1346-1362`).
            let mut header_before: Option<bool> = None;
            if !first
                && !seen_chordrest
                && measure.start_bar_line.is_repeat_start()
                && segment.kind == SegmentType::KeySig
                && segment.tick == measure.start_tick
                && measure
                    .segments
                    .get(segment_number + 1)
                    .is_some_and(|next| next.kind == SegmentType::ChordRest)
            {
                keyless_repeat = Some((seg, x, repeat_anchor));
            }
            if !repeat_one_bar && ghost_flags.get(segment_number).copied().unwrap_or(false) {
                // Keep the source segment slot aligned with the other staff's
                // events (their `event.segment` index must not shift) without
                // consuming any width.
                segment_bases.push(x);
                segment_minima.push(0);
                segment_stretch.push(0);
                segment_text_minima.push(0);
                continue;
            }
            // A one-bar repeat replaces every copied chord/rest on its staff
            // with one measure-rest-like sign (`measurelayout.cpp:1473-1514`).
            let repeat_skip =
                repeat_one_bar && segment.kind == SegmentType::ChordRest && repeat_placed;
            if !repeat_skip {
                if !seen_chordrest
                    && segment.kind == SegmentType::ChordRest
                    && measure.start_bar_line.is_repeat_start()
                {
                    if first {
                        // `HorizontalSpacing::minHorizontalDistance`
                        // (`horizontalspacing.cpp:1348-1362`) puts the
                        // start-repeat bar line after the last header segment
                        // with `systemHeaderDistance` /
                        // `systemHeaderTimeSigDistance` and the 1.5 sp floor;
                        // the first chord follows its full bar width plus
                        // `barNoteDistance`. The same `start_repeat_x`
                        // function positions the drawn bar in `layout.rs`.
                        let code = bar_code(measure.start_bar_line).0;
                        let (header_right, time_sig) =
                            crate::start_repeat::header_end_of_events(&events, &header_style);
                        let bar_left = crate::start_repeat::start_repeat_x(
                            header_right,
                            time_sig,
                            start_repeat_style,
                        );
                        x = bar_left
                            + crate::barline_width::width(BarCode(code), &bar_style)
                            + bar_note_distance
                            + first_seconds;
                    } else {
                        let code = bar_code(measure.start_bar_line).0;
                        let inc =
                            after_repeat_x(repeat_anchor, code, bar_note_distance, &bar_style);
                        if inc > x {
                            x = inc;
                        }
                        if let Some((key_segment, keyless_x, keyless_anchor)) = keyless_repeat {
                            if segment_number == usize::from(key_segment) + 1 {
                                // Same convention as `segment_bases`, which
                                // consumers compare it with: the chord origin,
                                // not the ink left edge (engraving.md §113).
                                let ink_left = keyless_x.max(after_repeat_x(
                                    keyless_anchor,
                                    code,
                                    bar_note_distance,
                                    &bar_style,
                                ));
                                start_repeat_chord_x = Some(
                                    ink_left - segment_shape_left(segment, segment_number, bottom),
                                );
                                keyless_repeat = None;
                            }
                        }
                    }
                }
                if !seen_chordrest
                    && segment.kind == SegmentType::ChordRest
                    && !measure.start_bar_line.is_repeat_start()
                {
                    if let Some((right, is_time, is_key)) = header_state {
                        header_before = Some(is_time);
                        let gap = |next: NextElement| match (is_time, is_key) {
                            (true, _) => header_layout::after_time_gap(next, &header_style),
                            (_, true) => header_layout::after_key_gap(next, &header_style),
                            _ => header_layout::after_clef_gap(next, &header_style),
                        };
                        let note_gap = gap(NextElement::NoteOrRest);
                        let arpeggio_gap = gap(NextElement::Arpeggio);
                        x = if first {
                            right + header_layout::header_exception_gap(is_time, &header_style)
                        } else {
                            header_arpeggio_delta = Some(arpeggio_gap - note_gap);
                            right + note_gap
                        };
                    }
                }
                if segment.kind == SegmentType::ChordRest {
                    seen_chordrest = true;
                    header_state = None;
                }
                if segment.kind == SegmentType::ChordRest {
                    let left = segment_shape_left(segment, segment_number, bottom);
                    if let Some(previous) = previous_chordrest_shape_left {
                        x += left - previous;
                    }
                    previous_chordrest_shape_left = Some(left);
                    current_segment_shape_left = left;
                } else if segment.kind != SegmentType::TimeTick {
                    previous_chordrest_shape_left = None;
                }
                // The atom grid stores `chord.x` (before the note's own
                // shape offset); events keep our ink-left coordinate.
                segment_bases.push(x - current_segment_shape_left);
                segment_minima.push(0);
                segment_stretch.push(0);
                segment_text_minima.push(0);
            }
            // // Port of `Segment::annotations()`: a text/dynamic annotation is
            // attached to a segment and a track, so its x is this segment's
            // shared x and it belongs to the staff of its track
            // (`engraving/dom/segment.h`, `horizontalspacing.cpp:262-327`).
            // Invisible annotations are not drawn (`ExportMusicXml::canWrite`).
            // A TimeTick segment carries no width (`Segment::isActive`,
            // `dom/segment.h:135`); `MeasureLayout::layoutTimeTickAnchors`
            // (`measurelayout.cpp:3038-3082`) places its items inside the
            // reference chord/rest segment's span.
            let time_anchor = (segment.kind == SegmentType::TimeTick)
                .then(|| crate::timetick::anchor_at_tick(measure, &boundaries, segment.tick))
                .flatten();
            let directions_before = directions.len();
            for annotation in &segment.annotations {
                if annotation.track().staff().index() != staff_index
                    || !annotation.annotation.visible()
                    || crate::invisible_items::hidden_fermata(&annotation.annotation)
                {
                    continue;
                }
                if crate::measure_repeat::annotation_is_copied(
                    score,
                    measure_index,
                    staff_index,
                    segment.tick,
                    &annotation.annotation,
                ) {
                    continue;
                }
                match &annotation.annotation {
                    Annotation::Dynamic(dynamic) => {
                        if let Some(render) = crate::dynamic_text::classify(dynamic) {
                            let kind = match render {
                                crate::dynamic_text::DynamicRender::Glyph(glyph) => {
                                    DirectionKind::Dynamic {
                                        glyph: Some(glyph),
                                        markup: None,
                                        subtype: None,
                                    }
                                }
                                crate::dynamic_text::DynamicRender::Text { markup, subtype } => {
                                    DirectionKind::Dynamic {
                                        glyph: None,
                                        markup: Some(markup),
                                        subtype,
                                    }
                                }
                            };
                            directions.push(DirectionAtom {
                                kind,
                                x,
                                segment: seg,
                                tick: (segment.tick - measure.start_tick).ticks(1920) as i32,
                                placement: dynamic.placement,
                                measure: ordinal,
                                offset: direction_offset(annotation.offset),
                                time: None,
                            });
                        }
                    }
                    // `TempoText::text()` is the printed markup: a metronome
                    // figure or the `<words>` read with it (`tempotext.cpp`,
                    // `direction.rs:386-399`).
                    Annotation::Tempo(tempo) => {
                        let text = tempo.text.plain();
                        // A global tempo is attached to every voice of a
                        // staff (Morandi's soprano/alto share one staff), but
                        // `tempoSystemFlag` makes it ONE system text: keep a
                        // single annotation per segment, text and placement
                        // instead of stacking identical runs.
                        let already = directions.iter().any(|direction| {
                            direction.segment == seg
                                && direction.placement == tempo.placement
                                && matches!(&direction.kind, DirectionKind::Tempo { text: prior } if prior == text)
                        });
                        if !text.is_empty() && !already {
                            directions.push(DirectionAtom {
                                kind: DirectionKind::Tempo {
                                    text: String::from(text),
                                },
                                x,
                                segment: seg,
                                tick: (segment.tick - measure.start_tick).ticks(1920) as i32,
                                placement: tempo.placement,
                                measure: ordinal,
                                offset: direction_offset(annotation.offset),
                                time: None,
                            });
                        }
                    }
                    // A `Fine` written as `<words>` arrives here; a `Fine`
                    // declared as a repeat marker is in `repeat_marks`
                    // instead and is drawn once by `place_repeat_marks`.
                    Annotation::StaffText(_)
                    | Annotation::Expression(_)
                    | Annotation::SystemText(_) => {
                        let rich = match &annotation.annotation {
                            Annotation::StaffText(value) | Annotation::Expression(value) => {
                                &value.text
                            }
                            Annotation::SystemText(value) => &value.text,
                            _ => unreachable!(),
                        };
                        if !rich.is_empty() {
                            let style = match &annotation.annotation {
                                Annotation::Expression(_) => FreeTextStyle::Expression,
                                Annotation::SystemText(_) => FreeTextStyle::System,
                                _ => FreeTextStyle::Staff,
                            };
                            let snap_to_dynamics = match &annotation.annotation {
                                Annotation::Expression(value) => value.snap_to_dynamics,
                                _ => true,
                            };
                            directions.push(DirectionAtom {
                                kind: DirectionKind::StaffText {
                                    text: rich.clone(),
                                    italic: crate::italic_text::drawn_italic(
                                        &annotation.annotation,
                                    ),
                                    style,
                                    snap_to_dynamics,
                                },
                                x,
                                segment: seg,
                                tick: (segment.tick - measure.start_tick).ticks(1920) as i32,
                                placement: annotation.annotation.placement(),
                                measure: ordinal,
                                offset: direction_offset(annotation.offset),
                                time: None,
                            });
                        }
                    }
                    // An instrument change is a segment `TextBase` laid out
                    // by `TLayout::layoutInstrumentChange`
                    // (`tlayout.cpp:3295-3310`) in the instrument-change
                    // style (`styledef.cpp:1613-1631`).
                    Annotation::InstrumentChange(change) => {
                        if !change.text.is_empty() {
                            directions.push(DirectionAtom {
                                kind: DirectionKind::InstrumentChange {
                                    text: change.text.clone(),
                                    size_pt: style.instrument_change_font_size,
                                },
                                x,
                                segment: seg,
                                tick: (segment.tick - measure.start_tick).ticks(1920) as i32,
                                placement: change.placement,
                                measure: ordinal,
                                offset: direction_offset(annotation.offset),
                                time: None,
                            });
                        }
                    }
                    // `TLayout::layoutRehearsalMark` (`tlayout.cpp:3462`): a
                    // centred bold text in the rehearsal-mark style.
                    Annotation::RehearsalMark(mark) => {
                        let text = mark.text.plain();
                        if !text.is_empty() {
                            directions.push(DirectionAtom {
                                kind: DirectionKind::RehearsalMark {
                                    text: String::from(text),
                                    frame: mark.frame,
                                },
                                x,
                                segment: seg,
                                tick: (segment.tick - measure.start_tick).ticks(1920) as i32,
                                placement: mark.placement,
                                measure: ordinal,
                                offset: direction_offset(annotation.offset),
                                time: None,
                            });
                        }
                    }
                    // `TLayout::layoutFermata` (`tlayout.cpp:1890-1950`): the
                    // symbol is centred on the chord (`ChordLayout::centerX`,
                    // `chordlayout.cpp:2450-2460`) or the rest
                    // (`Rest::centerX`, `rest.cpp:466-471`); a full-measure
                    // rest is centred in its measure, which is only known at
                    // layout time.
                    Annotation::Fermata(fermata) => {
                        let anchor = match segment.element(annotation.track()) {
                            Some(SegmentItem::ChordRest(cr)) => match &cr.kind {
                                ChordRestKind::Chord(chord) => FermataAnchor::Offset(
                                    chord
                                        .notes
                                        .first()
                                        .map(|id| {
                                            let note = score.note(*id);
                                            let inverse = crate::written_pitch::staff_inverse(
                                                score,
                                                staff_index,
                                                segment.tick,
                                            );
                                            let tick = (segment.tick - measure.start_tick)
                                                .ticks(1920)
                                                as i32;
                                            let up = chord_stem_up(
                                                chord,
                                                cr,
                                                score,
                                                bottom,
                                                tick,
                                                u32::from(annotation.track().voice()),
                                                &voice_spans,
                                                inverse,
                                                extra,
                                            );
                                            glyph_centre(crate::notehead::head_name(
                                                note.head,
                                                &note.head_group,
                                                cr.duration.kind,
                                                up,
                                            ))
                                        })
                                        .unwrap_or(SP / 2),
                                ),
                                ChordRestKind::Rest(_) => {
                                    if cr.duration.kind == DurationType::Measure
                                        || cr.duration.ticks() == measure.len
                                    {
                                        FermataAnchor::MeasureRest
                                    } else {
                                        FermataAnchor::Offset(glyph_centre(rest_name(
                                            duration_code(cr.duration.kind),
                                        )))
                                    }
                                }
                            },
                            _ => FermataAnchor::Offset(SP / 2),
                        };
                        directions.push(DirectionAtom {
                            kind: DirectionKind::Fermata {
                                glyph: fermata_glyph(fermata.kind, fermata.placement),
                                anchor,
                            },
                            x,
                            segment: seg,
                            tick: (segment.tick - measure.start_tick).ticks(1920) as i32,
                            placement: fermata.placement,
                            measure: ordinal,
                            offset: direction_offset(annotation.offset),
                            time: None,
                        });
                    }
                    // MuseScore draws a Harmony through `TLayout::layoutHarmony`
                    // (`tlayout.cpp:1818-1860`): a text in the chord-symbol
                    // style, above the staff unless the model says below.
                    Annotation::Harmony(harmony) => {
                        let text = if harmony.text.is_empty() {
                            harmony.name.as_str()
                        } else {
                            harmony.text.as_str()
                        };
                        let diagram = harmony
                            .fret_diagram
                            .as_ref()
                            .filter(|diagram| crate::fret_diagram::drawn(diagram));
                        if let Some(diagram) = diagram {
                            directions.push(DirectionAtom {
                                kind: DirectionKind::FretDiagram {
                                    diagram: diagram.clone(),
                                    text: String::from(text),
                                },
                                x,
                                segment: seg,
                                tick: (segment.tick - measure.start_tick).ticks(1920) as i32,
                                placement: Placement::Above,
                                measure: ordinal,
                                offset: None,
                                time: None,
                            });
                        } else if !text.is_empty() {
                            directions.push(DirectionAtom {
                                kind: DirectionKind::Harmony {
                                    text: String::from(text),
                                    grid: harmony.from_chord_names,
                                    chord_changes: harmony.chord_changes,
                                },
                                x,
                                segment: seg,
                                tick: (segment.tick - measure.start_tick).ticks(1920) as i32,
                                placement: harmony.placement,
                                measure: ordinal,
                                offset: direction_offset(annotation.offset),
                                time: None,
                            });
                        }
                    }
                    Annotation::FiguredBass(fb) => {
                        directions.push(DirectionAtom {
                            kind: DirectionKind::FiguredBass(
                                fb.clone(),
                                (segment.tick - measure.start_tick).ticks(1920) as i32,
                            ),
                            x,
                            segment: seg,
                            tick: (segment.tick - measure.start_tick).ticks(1920) as i32,
                            placement: annotation.annotation.placement(),
                            measure: ordinal,
                            offset: direction_offset(annotation.offset),
                            time: None,
                        });
                    }
                    _ => {}
                }
            }
            if let Some(anchor) = time_anchor {
                let reference_base = segment_bases
                    .get(usize::from(anchor.reference))
                    .copied()
                    .unwrap_or(x);
                let time_x = crate::timetick::interpolated_x(reference_base, x, &anchor);
                for direction in &mut directions[directions_before..] {
                    direction.time = Some(anchor);
                    direction.x = time_x;
                }
                timing.time_ticks.push(seg);
                continue;
            }
            if segment.kind == SegmentType::TimeTick {
                timing.time_ticks.push(seg);
                continue;
            }
            if repeat_one_bar && segment.kind == SegmentType::ChordRest && !repeat_skip {
                repeat_placed = true;
                // `Segment::ticks()` (`measure.cpp:3423-3429`) and
                // `computeSegmentDurationStretch` (`horizontalspacing.cpp:
                // 748-781`): the repeated staff reserves its segment's own
                // duration to the next active segment and shortest chord/rest,
                // not the whole measure. The sign itself is centred later by
                // `MeasureLayout::layoutMeasureElements` and reserves nothing
                // else (`measurelayout.cpp:1473-1514`).
                let next_tick = measure
                    .segments
                    .iter()
                    .enumerate()
                    .filter(|(index, segment)| {
                        !ghost_flags.get(*index).copied().unwrap_or(false)
                            && crate::timetick::is_duration_boundary(segment, score)
                    })
                    .map(|(_, segment)| segment.tick)
                    .filter(|&next| next > segment.tick)
                    .min()
                    .unwrap_or(measure.start_tick + measure.len);
                let seg_ticks = next_tick - segment.tick;
                let seg_ticks = if seg_ticks.is_positive() {
                    seg_ticks
                } else {
                    Fraction::new(1, 1920)
                };
                let (shortest, _) = shortest_in(segment);
                // // Port of `HorizontalSpacing::computeSegmentDurationStretch`
                // (`horizontalspacing.cpp:748-781`): `prev(SegmentType::ChordRest)`
                // is the previous chord/rest segment of the measure (disabled
                // and ghost segments skipped), and the polyrhythm branch uses
                // its shortest duration when it is shorter and not adjacent.
                let prev_stretch = measure.segments[..segment_number]
                    .iter()
                    .enumerate()
                    .rev()
                    .find(|(index, segment)| {
                        !ghost_flags.get(*index).copied().unwrap_or(false)
                            && segment.kind == SegmentType::ChordRest
                    })
                    .map(|(_, prev_seg)| {
                        let (prev_shortest, _) = shortest_in(prev_seg);
                        let prev_ticks = segment.tick - prev_seg.tick;
                        (prev_ticks, prev_shortest)
                    });
                let seg_stretch = crate::inactive_segments::segment_duration_stretch_fraction(
                    style.measure_spacing,
                    seg_ticks,
                    shortest,
                    prev_stretch,
                );
                if let Some(last) = segment_stretch.last_mut() {
                    *last = seg_stretch;
                }
                let natural_width = QUARTER_NOTE_SPACE * seg_stretch
                    / ((style.spacing_density * SP as f64) as i32).max(1);
                events.push(crate::measure_repeat::atom(
                    measure,
                    ordinal,
                    staff_index,
                    seg,
                    x,
                    measure_ticks_all,
                ));
                spring += seg_stretch;
                x += natural_width;
                continue;
            }
            if repeat_skip {
                continue;
            }
            let tick = (segment.tick - measure.start_tick).ticks(1920) as i32;
            let inverse = crate::written_pitch::staff_inverse(score, staff_index, segment.tick);
            // // Port of `MeasureLayout::barLinesSetSpan` (`measurelayout.cpp:
            // 1552-1583`): a segment of type BarLine inside the measure is a
            // real bar line; `TDraw::draw(BarLine*)` draws it at its segment x.
            // The next chord keeps `barNoteDistance` after it, as the first
            // chord of a measure does (`Sid::barNoteDistance`).
            if segment.kind == SegmentType::BarLine {
                if let Some((_, SegmentItem::BarLine(bar))) = segment
                    .iter_elements()
                    .find(|(_, item)| matches!(item, SegmentItem::BarLine(_)))
                {
                    // A bar line with no following chord/rest closes the
                    // measure: it replaces the generated end bar line instead of
                    // being drawn beside it (see `closing_bar`).
                    let trailing = !measure
                        .segments
                        .iter()
                        .skip(segment_number + 1)
                        .any(|s| s.kind == SegmentType::ChordRest);
                    if trailing {
                        closing_bar = Some((
                            bar_code(bar.kind),
                            crate::barline_types::span(bar.kind, Some(bar)),
                        ));
                    } else {
                        let bc = bar_code(bar.kind);
                        mid_bars.push((seg, bc, crate::barline_types::span(bar.kind, Some(bar))));
                        // A repeat bar is wider than a thin bar: clear its
                        // full right extent, not just `bar_note_distance`.
                        let increment =
                            { crate::barline_width::width(bc, &bar_style) + bar_note_distance };
                        x += increment;
                        follows_bar_line = true;
                        // The bar line, not the header, is now the previous
                        // element: `needsHeaderSpacingExceptions`
                        // (`horizontalspacing.cpp:1346-1362`) no longer
                        // applies and must not pull `x` back to the header.
                        header_state = None;
                        header_arpeggio_delta = None;
                    }
                }
                continue;
            }
            let segment_staff = |track: Track| track.staff().index() == staff_index;
            if segment.kind == SegmentType::ChordRest {
                // P1: fixed proportional spacing, one x per chord/rest segment
                // (plan §4, stage 1; P2 replaces this with real springs). All
                // voices of a segment share that x; MuseScore forces their
                // stem directions by track parity (`chordlayout.cpp:1584`).
                let chord_rests: Vec<(u32, &_)> = segment
                    .iter_elements()
                    .filter(|(track, _)| segment_staff(*track))
                    .filter_map(|(track, item)| match item {
                        SegmentItem::ChordRest(cr) => Some((track.voice() as u32, cr)),
                        _ => None,
                    })
                    .collect();
                let has_shown_chord_rest = segment.iter_elements().any(|(track, item)| {
                    staff_shown(track) && matches!(item, SegmentItem::ChordRest(_))
                });
                // An annotation-only `ChordRest` segment is active in
                // MuseScore: `Segment::allElementsInvisible` is always false
                // for a ChordRest segment (`dom/segment.cpp:1360-1368`), so
                // `HorizontalSpacing` keeps it and gives it a duration spring
                // (`horizontalspacing.cpp:262-331`). A segment with neither a
                // shown chord/rest nor an annotation keeps its old behaviour.
                if !has_shown_chord_rest {
                    if segment.annotations.is_empty() {
                        continue;
                    }
                    timing.annotation_chords.push(seg);
                }
                // // Port of `computeSegmentDurationStretch`
                // (`horizontalspacing.cpp:748-781`): one stretch per
                // **segment**, from its ticks and the shortest chord/rest it
                // contains (`shortestCR`; polyphonic segments with a longer
                // note use `stretch(shortest) * segTicks / shortest`). The
                // former per-voice spring counted each voice of a shared
                // segment twice and halved the justification force.
                // The next chord/rest in *time*: the model keeps one
                // `Segment` per voice, so the list is not necessarily sorted
                // by tick (two voices at the same tick, or a voice added
                // after another). A later segment at an earlier tick would
                // otherwise clamp `segTicks` to one tick and collapse the
                // segment's spring.
                let next_tick = measure
                    .segments
                    .iter()
                    .enumerate()
                    .filter(|(index, segment)| {
                        !ghost_flags.get(*index).copied().unwrap_or(false)
                            && crate::timetick::is_duration_boundary(segment, score)
                    })
                    .map(|(_, segment)| segment.tick)
                    .filter(|&next| next > segment.tick)
                    .min()
                    .unwrap_or(measure.start_tick + measure.len);
                let seg_ticks = next_tick - segment.tick;
                let seg_ticks = if seg_ticks.is_positive() {
                    seg_ticks
                } else {
                    Fraction::new(1, 1920)
                };
                // System-wide shortest across the shown staves, like
                // `Segment::shortestChordRest()` used by
                // `HorizontalSpacing::computeSegmentDurationStretch`
                // (`horizontalspacing.cpp:755-787`): one staff's full-measure
                // rest must not widen a segment that carries sixteenths on
                // another staff. With no counted chord/rest at all (an
                // annotation-only segment or one whose elements are all
                // invisible in a measure with voices), the measure's length is
                // the initial value of that function.
                // // Port of `Segment::shortestChordRest`
                // (`segment.cpp:2905-2922`): `actualTicks()`, so a tuplet
                // member counts for its sounding length; gap rests and
                // invisible elements under a voice 2..4 are skipped; copied
                // one-bar repeat content is replaced by the repeat sign.
                let (shortest, _) = shortest_in(segment);
                let slope = style.measure_spacing;
                // // Port of `computeSegmentDurationStretch`
                // (`horizontalspacing.cpp:748-781`, `inactive_segments.rs`):
                // every chord/rest segment takes the polyrhythm branch when its
                // shortest chord/rest differs from its ticks and the previous
                // chord/rest segment has a shorter, non-adjacent shortest. A
                // segment counting no chord/rest has the measure's duration as
                // `shortest`, so it borrows the previous shortest as before.
                let prev_stretch = measure.segments[..segment_number]
                    .iter()
                    .enumerate()
                    .rev()
                    .find(|(index, segment)| {
                        !ghost_flags.get(*index).copied().unwrap_or(false)
                            && segment.kind == SegmentType::ChordRest
                    })
                    .map(|(_, prev_seg)| {
                        let (prev_shortest, _) = shortest_in(prev_seg);
                        let prev_ticks = segment.tick - prev_seg.tick;
                        (prev_ticks, prev_shortest)
                    });
                let seg_stretch = crate::inactive_segments::segment_duration_stretch_fraction(
                    slope,
                    seg_ticks,
                    shortest,
                    prev_stretch,
                );
                // `segment->setStretch` (`horizontalspacing.cpp:730-738`);
                // MMRest segments take their own stretch (`:750-752`).
                if let Some(last) = segment_stretch.last_mut() {
                    *last = if mm_stretch > 0 {
                        mm_stretch
                    } else {
                        seg_stretch
                    };
                }
                // // Port of `chordRestSegmentNaturalWidth`
                // (`horizontalspacing.cpp:730-745`): `3.5 sp * stretch /
                // spacingDensity`, bounded below by the notehead, accidental,
                // dot and `minNoteDistance` widths (`:1216-1276`).
                let natural_width = QUARTER_NOTE_SPACE * seg_stretch
                    / ((style.spacing_density * SP as f64) as i32).max(1);
                if chord_rests.is_empty() {
                    // // Port of `HorizontalSpacing::spaceSegments`
                    // (`horizontalspacing.cpp:262-327`): the segment list and
                    // its x cursor are shared by the whole system, so a staff
                    // with nothing at this tick adds no shape demand of its
                    // own but still consumes the segment's duration gap
                    // (`:730-745`). Skipping it collapsed long notes onto
                    // their first tick (Minuit chrétien, dotted whole notes);
                    // a fixed 1.5 sp per empty tick inflated every gap
                    // (Douce nuit).
                    x += natural_width;
                    follows_bar_line = false;
                    continue;
                }
                let text_widths = if TEXT_WIDTH_SPACING {
                    attached_text_widths(segment, metrics)
                } else if metrics.harmony_spacing {
                    // Harmony was already reserved for *every* segment above;
                    // only tempo keeps the old centred-text rule here.
                    let widths = attached_text_widths(segment, metrics);
                    [0, 0, widths[2]]
                } else {
                    [0; 3]
                };
                // Tempo only while its measured switch is on; harmony was
                // handled above, lyrics by `lyric_shape_widths` below.
                let segment_start = events.len();
                // Tempo keeps the centred-text rule; harmony uses the ink
                // rule above on every segment, not just ChordRests.
                if text_widths[2] > 0 && last_text[2].1 > 0 {
                    let needed = (last_text[2].1 + text_widths[2]) / 2;
                    let have = measure_origin + x - last_text[2].0;
                    if have < needed {
                        text_extra += needed - have;
                    }
                }
                if text_widths[2] > 0 {
                    last_text[2] = (measure_origin + x, text_widths[2]);
                }
                // // Port of `horizontalspacing.cpp:262-327`
                // (`collectSegments`/`computeMinWidth`): a segment's minimum
                // width is the largest demand among the staves sharing that
                // tick. Voices of one staff share the segment too, so the
                // widest voice wins instead of the last one processed.
                let mut max_ink_right = 0i32;
                let mut max_segment_width = 0i32;
                let mut min_deficit = 0i32;
                let mut current_shapes: Vec<(u32, u16, i32, bool, Vec<i32>)> = Vec::new();
                for (track, cr) in chord_rests {
                    // Same rank as `writeMeasureTracks` in the MusicXML
                    // exporter, which also counts rests and skips time-tick
                    // segments (`exportmusicxml.rs:1282-1393`).
                    let chord_rank = chord_ranks.get_mut(track as usize).map_or(0, |rank| {
                        let current = *rank;
                        *rank += 1;
                        current
                    });
                    let staff_raw = staff_index as u32;
                    let duration = duration_code(cr.duration.kind);
                    let stretch = if mm_stretch > 0 && matches!(cr.kind, ChordRestKind::Rest(_)) {
                        mm_stretch
                    } else {
                        seg_stretch
                    };
                    // Stem direction of this chord (beam override included),
                    // needed for the notehead table and the chord shape.
                    let chord_up = match &cr.kind {
                        ChordRestKind::Chord(chord) => moved_ups
                            .get(track as usize)
                            .and_then(|ups| ups.get(segment_number).copied().flatten())
                            .or_else(|| {
                                beam_ups
                                    .get(track as usize)
                                    .and_then(|ups| ups[segment_number])
                            })
                            .unwrap_or_else(|| {
                                chord_stem_up(
                                    chord,
                                    cr,
                                    score,
                                    bottom,
                                    tick,
                                    track,
                                    &voice_spans,
                                    inverse,
                                    extra,
                                )
                            }),
                        ChordRestKind::Rest(_) => false,
                    };
                    // Right edge of the chord/rest shape, `Shape::right()`
                    // (`chordlayout.cpp:3283-3298, 3352-3469`): the head,
                    // then the dots that extend to its right. Accidentals
                    // are on the left side (`crate::side_shapes`). The head
                    // width is the real glyph width, not the nominal black
                    // head (`dom/note.cpp:983-986`, `:1092-1095`).
                    let head_width = match &cr.kind {
                        ChordRestKind::Chord(chord) => {
                            let mut width = 0;
                            let mut any = false;
                            for id in &chord.notes {
                                let Some(note) = score.notes.get(id.index()) else {
                                    continue;
                                };
                                let name = crate::notehead::head_name(
                                    note.head,
                                    &note.head_group,
                                    cr.duration.kind,
                                    chord_up,
                                );
                                width = width.max(glyph_width(name));
                                any = true;
                            }
                            if any {
                                width
                            } else {
                                glyph_width("noteheadBlack")
                            }
                        }
                        ChordRestKind::Rest(_) => glyph_width("noteheadBlack"),
                    };
                    let mut ink_right = head_width;
                    if cr.duration.dots > 0 {
                        // `ChordLayout::fillShape` dot column
                        // (`chordlayout.cpp:265-269`): `dotNoteDistance`
                        // once, then `dotDotDistance` between dots, plus the
                        // `augmentationDot` glyph, from the score style.
                        let dot_note = (style.dot_note_distance_sp * SP as f64) as i32;
                        let dot_dot = (style.dot_dot_distance_sp * SP as f64) as i32;
                        ink_right += dot_note
                            + (i32::from(cr.duration.dots) - 1) * dot_dot
                            + glyph_width("augmentationDot");
                    }
                    // Heads mirrored across the stem belong to the shape, on
                    // the right of an up stem and the left of a down one.
                    let (mirrored_left, mirrored_right) = match &cr.kind {
                        ChordRestKind::Chord(chord) => {
                            let notes = note_atoms(
                                chord,
                                score,
                                cr.duration.kind,
                                bottom,
                                inverse,
                                extra,
                                None,
                                chord_up,
                                NoteIdentity::default(),
                            );
                            if has_seconds(&notes) {
                                crate::seconds::extents(&notes, chord_up, 1024, strokes)
                            } else {
                                (0, 0)
                            }
                        }
                        ChordRestKind::Rest(_) => (0, 0),
                    };
                    ink_right += mirrored_right;
                    let beams = duration.saturating_sub(4);
                    // A traditional flag is drawn only when the chord is not
                    // beamed. `beamed_for_segment` mirrors the page's beam
                    // groups (`layout::beamed_flags`): a rest separates
                    // chords, so an isolated eighth followed by rests does
                    // carry its flag and must reserve its width; reserving it
                    // for beamed groups would over-space them (see the
                    // `beamed_eighths_do_not_widen` test).
                    let voice = track as usize;
                    let beamed = voice < 4
                        && beamed_for_segment
                            .get(voice)
                            .and_then(|flags| flags.get(segment_number))
                            .copied()
                            .unwrap_or(false);
                    // A rest draws a rest glyph, never a chord flag.
                    let flag_drawn =
                        beams > 0 && !beamed && matches!(cr.kind, ChordRestKind::Chord(_));
                    if flag_drawn && chord_up {
                        let flag_w = crate::atoms::flag_name(duration, true)
                            .map(glyph_width)
                            .unwrap_or(0);
                        // // Port of `horizontalspacing.cpp`
                        // (`shape.right()` + `minNoteDistance`): the hook
                        // is part of the chord's right shape, anchored on
                        // the stem (`chordlayout.cpp:483-501`), whose axis
                        // sits `stemWidth` inside the head's right edge.
                        // Without that inset the reserve was one stem too
                        // wide (Douce nuit, Conducteur: 17 pages with it).
                        ink_right = ink_right.max(head_width - strokes.stem_width + flag_w);
                    }
                    // The tremolo bars of an up stem reach past the head.
                    if let ChordRestKind::Chord(chord) = &cr.kind {
                        if let Some(tremolo) = chord.tremolo {
                            ink_right = crate::tremolos::right_extent(
                                Some((tremolo, chord.tremolo_two_chord)),
                                chord_up,
                                head_width,
                                strokes,
                            )
                            .map_or(ink_right, |right| ink_right.max(right));
                        }
                    }
                    max_ink_right = max_ink_right.max(ink_right);
                    // // Port of `spaceAgainstPreviousSegments`
                    // (`horizontalspacing.cpp:343-417`) and
                    // `minHorizontalDistance`/`computeNotePadding`
                    // (`:1216-1266`, `:1472-1487`): the minimum distance is
                    // enforced between this shape and the staff's previous
                    // one, never inside a segment that has nothing on this
                    // staff. Same-voice heads keep the table's 0.1 sp, raised
                    // to `minNoteDistance` only when the shapes intersect
                    // vertically; a note head is one staff space tall, so two
                    // heads intersect when their lines differ by at most two
                    // half-spaces. Different voices kern (no distance at all)
                    // unless they intersect.
                    let is_rest = matches!(cr.kind, ChordRestKind::Rest(_));
                    let lines: Vec<i32> = match &cr.kind {
                        ChordRestKind::Chord(chord) => crate::written_pitch::written_lines(
                            chord, score, bottom, inverse, extra,
                        ),
                        ChordRestKind::Rest(_) => Vec::new(),
                    };
                    if !last_cr_shapes.is_empty() {
                        // The segment's shape is the union of its voices, so
                        // every element of the previous segment is compared
                        // with every element of this one (`minHorizontalDistance`,
                        // `horizontalspacing.cpp:1216-1266`). `minNoteDistance`
                        // is raised only for a rest pair or a same-voice pair
                        // whose shapes intersect (`computeNotePadding`,
                        // `:1472-1487`).
                        for (last_track, last_segment, last_x, last_ink, last_rest, last_lines) in
                            &last_cr_shapes
                        {
                            let same_voice = *last_track == track;
                            let intersects = !is_rest
                                && !*last_rest
                                && lines.iter().any(|line| {
                                    last_lines
                                        .iter()
                                        .any(|previous| (line - previous).abs() <= 2)
                                });
                            let needed = if is_rest || *last_rest {
                                // NOTE→REST is 0.5 sp in the padding table
                                // (`paddingtable.cpp:58`).
                                *last_ink + (style.min_note_distance_sp * SP as f64) as i32
                            } else if intersects {
                                *last_ink
                                    + if same_voice {
                                        (style.min_note_distance_sp * SP as f64) as i32
                                    } else {
                                        SP / 10
                                    }
                            } else if same_voice {
                                *last_ink + SP / 10
                            } else {
                                // Different voices kern: a KERNING pair
                                // without vertical intersection states no
                                // distance at all (`horizontalspacing.cpp:
                                // 1248-1272`).
                                0
                            };
                            // A kerning pair (0) states no distance at all.
                            let needed = if needed > 0 {
                                needed + mirrored_left
                            } else {
                                needed
                            };
                            let have = x - *last_x;
                            min_deficit = min_deficit.max(needed - have);
                            // The spans between the two shapes may lose their
                            // spring but never this distance.
                            reserve_minimum(
                                &mut segment_minima,
                                &segment_bases,
                                x,
                                *last_segment,
                                seg,
                                needed,
                            );
                        }
                    }
                    current_shapes.push((track, seg, ink_right, is_rest, lines));
                    let this_segment_width = QUARTER_NOTE_SPACE * stretch
                        / ((style.spacing_density * SP as f64) as i32).max(1);
                    max_segment_width = max_segment_width.max(this_segment_width);
                    // `TDraw::drawRest` (`tdraw.cpp:723`) ne grave pas un
                    // silence « gap » (`!item->isGap() || debugDrawGap()`), et
                    // `RestLayout::layout` (`restlayout.cpp:42`) sort
                    // immédiatement pour lui. Les silences invisibles ne sont
                    // pas dessinés non plus. Le segment garde sa largeur : le
                    // trou occupe toujours sa place dans la mesure.
                    if cr.rest_ref().is_some_and(|rest| rest.gap || !rest.visible) {
                        continue;
                    }
                    match &cr.kind {
                        ChordRestKind::Chord(chord) => {
                            // Grace notes share the main note's segment.
                            // Those before it are placed, and their room
                            // reserved, by `crate::grace::place` once every
                            // voice of the segment is known. Those after it
                            // keep this provisional stacking to the left.
                            let head_w = glyph_width("noteheadBlack");
                            let grace_w = head_w * 7 / 10;
                            let step = grace_w + MIN_NOTE_DISTANCE * 7 / 10;
                            let mut grace_x = x
                                - head_w
                                - MIN_NOTE_DISTANCE
                                - grace_w
                                - step * (chord.grace_chords.len() as i32 - 1).max(0);
                            // In written order: placement and beams read the
                            // events left to right.
                            for (grace_index, grace) in chord.grace_chords.iter().enumerate() {
                                // The exporter keeps the original index in
                                // `grace_chords` and derives the side from the
                                // grace type (`grace_is_after`, :3695).
                                let before = !matches!(
                                    grace.chord.grace.unwrap_or(GraceType::Appoggiatura),
                                    GraceType::Grace8After
                                        | GraceType::Grace16After
                                        | GraceType::Grace32After
                                );
                                let grace_identity = NoteIdentity::grace(
                                    ordinal,
                                    staff_raw,
                                    track as u8,
                                    chord_rank,
                                    grace_index,
                                    0,
                                    before,
                                );
                                let g_duration = duration_code(grace.duration.kind);
                                // // Port of `ChordLayout::computeUp`
                                // (`chordlayout.cpp:1584-1595`): a grace note
                                // points up unless the staff has voices. Its
                                // interval starts on the main chord
                                // (`engravingitem.cpp:578-590`) and lasts its
                                // own duration.
                                let grace_len =
                                    duration_ticks(g_duration, grace.duration.dots).max(1);
                                let multi_voice = crate::voices::has_voices(
                                    voice_spans.iter().copied(),
                                    tick,
                                    tick + grace_len,
                                );
                                let g_up = match grace.chord.engraving.stem {
                                    StemDirection::Up => true,
                                    StemDirection::Down => false,
                                    StemDirection::Auto => !multi_voice || track.is_multiple_of(2),
                                };
                                let notes = note_atoms(
                                    &grace.chord,
                                    score,
                                    grace.duration.kind,
                                    bottom,
                                    inverse,
                                    extra,
                                    extra.is_some().then_some(&mut accidental_state),
                                    g_up,
                                    grace_identity,
                                );
                                if !notes.is_empty() {
                                    let lines: Vec<i32> =
                                        notes.iter().map(|note| note.line).collect();
                                    let heads: Vec<&str> =
                                        notes.iter().map(|note| note.head).collect();
                                    record_note_places(
                                        &mut note_places,
                                        &grace.chord,
                                        &notes,
                                        seg,
                                        ordinal,
                                        track as u8,
                                        g_up,
                                    );
                                    // `StemLayout::calcDefaultStemLength`
                                    // (`stemlayout.cpp:42-160`) with the chord's
                                    // `intrinsicMag()` (0.7 for a grace chord,
                                    // `chord.cpp:2059-2064`): only the stem part
                                    // is scaled, and the reductions and the
                                    // middle-line target use the scaled end.
                                    let stem_len = stem_length_mag(
                                        &lines,
                                        &heads,
                                        g_up,
                                        g_duration,
                                        g_duration.saturating_sub(4),
                                        false,
                                        crate::grace::GRACE_MAG,
                                    );
                                    let grace_id =
                                        notes.first().map_or(grace_identity, |note| note.id);
                                    let fingerings =
                                        crate::fingerings::of_notes(&grace.chord, &notes, score);
                                    events.push(Atom {
                                        x: grace_x,
                                        kind: AtomKind::Chord,
                                        chord: Some(ChordAtom {
                                            duration: g_duration,
                                            dots: grace.duration.dots,
                                            grace: true,
                                            slash: grace.chord.grace_slash
                                                || grace.chord.grace
                                                    == Some(GraceType::Acciaccatura),
                                            stem_up: g_up,
                                            stem_len,
                                            notes,
                                            shared_head: false,
                                            note_parens: Vec::new(),
                                        }),
                                        voice: track,
                                        measure: measure.number,
                                        beams: g_duration.saturating_sub(4),
                                        beam_mode: BeamMode::Auto,
                                        beam_start: false,
                                        beam_dir: None,
                                        grace: true,
                                        // Grace notes follow their chord
                                        // to its staff.
                                        staff_move: chord.staff_move,
                                        segment: seg,
                                        lyrics: Vec::new(),
                                        id: grace_id,
                                        articulations: grace.chord.articulations.clone(),
                                        ornaments: grace.chord.ornaments.clone(),
                                        fingerings,
                                        ..Default::default()
                                    });
                                }
                                grace_x += step;
                            }
                            let chord_identity =
                                NoteIdentity::note(ordinal, staff_raw, track as u8, chord_rank, 0);
                            let mut lines = crate::written_pitch::written_lines(
                                chord, score, bottom, inverse, extra,
                            );
                            lines.sort_unstable();
                            let chord_len = crate::voices::model_ticks(score, cr, 0);
                            let multi_voice = crate::voices::has_voices(
                                voice_spans.iter().copied(),
                                tick,
                                tick + chord_len,
                            );
                            // A beamed chord takes its beam's direction
                            // before `layoutChords1` weighs it
                            // (`crate::beam_up`).
                            let up = moved_ups
                                .get(track as usize)
                                .and_then(|ups| ups.get(segment_number).copied().flatten())
                                .or_else(|| {
                                    beam_ups
                                        .get(track as usize)
                                        .and_then(|ups| ups[segment_number])
                                })
                                .unwrap_or_else(|| {
                                    stem_up(&lines, chord.engraving.stem, multi_voice, track)
                                });
                            let notes = note_atoms(
                                chord,
                                score,
                                cr.duration.kind,
                                bottom,
                                inverse,
                                extra,
                                extra.is_some().then_some(&mut accidental_state),
                                up,
                                chord_identity,
                            );
                            let chord_x = x;
                            let heads: Vec<&str> = notes.iter().map(|n| n.head).collect();
                            record_note_places(
                                &mut note_places,
                                chord,
                                &notes,
                                seg,
                                ordinal,
                                track as u8,
                                up,
                            );
                            let beams = duration.saturating_sub(4);
                            // A chord is beamed when its own `BeamMode` says
                            // so; otherwise a duration below a quarter carries
                            // a traditional flag (`chord.cpp:1067-1075`).
                            let beamed = beams > 0
                                && !matches!(
                                    cr.engraving.beam_mode,
                                    BeamMode::Auto | BeamMode::None
                                );
                            let event_identity =
                                notes.first().map_or(chord_identity, |note| note.id);
                            let fingerings = crate::fingerings::of_notes(chord, &notes, score);
                            let tremolo = chord
                                .tremolo
                                .filter(|_| chord.grace.is_none())
                                .map(|tremolo| (tremolo, chord.tremolo_two_chord));
                            let chord_atom = ChordAtom {
                                duration,
                                dots: cr.duration.dots,
                                grace: false,
                                slash: chord.grace_slash
                                    || chord.grace == Some(GraceType::Acciaccatura),
                                stem_up: up,
                                stem_len: crate::tremolos::stem_length(
                                    tremolo, &lines, &heads, up, duration, beams, beamed,
                                ),
                                notes,
                                shared_head: false,
                                note_parens: Vec::new(),
                            };
                            let trill_cue = trill_cues
                                .iter()
                                .find(|(tick_value, voice, _)| {
                                    *tick_value == segment.tick && *voice == track as u8
                                })
                                .map(|(_, _, cue)| {
                                    let line = note_line(cue.tpc, cue.pitch, bottom);
                                    let head = crate::notehead::head_name(
                                        cue.head,
                                        &scoretk_core::model::NoteHeadGroup::Normal,
                                        DurationType::Quarter,
                                        up,
                                    );
                                    crate::trill_cue_note::layout_cue(
                                        cue,
                                        line,
                                        head,
                                        style,
                                        track as u8,
                                    )
                                });
                            let mut chord_event = Atom {
                                x: chord_x,
                                kind: AtomKind::Chord,
                                chord: Some(chord_atom),
                                voice: track,
                                measure: measure.number,
                                // // Port of `ChordRest::beams()` in
                                // `engraving/dom/chordrest.cpp`: one stroke
                                // per duration step below a quarter.
                                beams: duration.saturating_sub(4),
                                beam_mode: cr.engraving.beam_mode,
                                beam_explicit: cr.engraving.beam_mode != BeamMode::Auto,
                                beam_start: cr.engraving.beam_start,
                                beam_dir: cr.engraving.beam_direction,
                                grace: chord.grace.is_some(),
                                segment: seg,
                                lyrics: cr
                                    .lyrics
                                    .iter()
                                    .map(|lyric| LyricAtom {
                                        verse: lyric.verse,
                                        text: lyric.text.clone(),
                                        stanza: lyric.stanza.clone(),
                                        syllabic: lyric.syllabic,
                                        placement: lyric.placement,
                                        // `LyricsLine::isEndMelisma()` is
                                        // `lyrics()->ticks().isNotZero()`
                                        // (`dom/lyricsline.h:144`): a zero
                                        // `<ticks>` is not an extender.
                                        melisma: lyric
                                            .melisma
                                            .is_some_and(|ticks| !ticks.is_zero()),
                                        melisma_end: lyric.melisma.and_then(|ticks| {
                                            melisma_end(
                                                score,
                                                Track::new(
                                                    score.staves[staff_index].id,
                                                    track as u8,
                                                ),
                                                measure_index,
                                                segment_number,
                                                ticks,
                                            )
                                        }),
                                    })
                                    .collect(),
                                id: event_identity,
                                articulations: chord.articulations.clone(),
                                ornaments: chord.ornaments.clone(),
                                fingerings,
                                arpeggio: chord
                                    .arpeggio
                                    .as_ref()
                                    .filter(|a| a.visible && chord.grace.is_none())
                                    .map(|a| a.kind),
                                chord_line: chord.chord_line,
                                tremolo,
                                tuplets: tuplet_chain(score, cr.tuplet),
                                stem_dir: match chord.engraving.stem {
                                    StemDirection::Auto => None,
                                    direction => Some(direction),
                                },
                                ..Default::default()
                            };
                            let voice = track;
                            let prev = prev_beam
                                .iter()
                                .rev()
                                .find(|(track, _)| *track == voice)
                                .map_or(0, |&(_, ticks)| ticks);
                            chord_event.tick = tick;
                            chord_event.ticks = duration_ticks(duration, cr.duration.dots);
                            chord_event.staff_move = chord.staff_move;
                            if !chord_event.grace {
                                let beats = beat_subdivisions
                                    .iter()
                                    .find(|(track_voice, _)| *track_voice == voice)
                                    .map_or(&[][..], |(_, beats)| beats.as_slice());
                                let minimum = subdivision_min(time_denominator, tick, beats);
                                chord_event.beam_mode = beam_mode_for(
                                    chord_event.beam_mode,
                                    false,
                                    (duration, cr.duration.dots),
                                    tick,
                                    prev,
                                    &groups,
                                    minimum,
                                );
                                // A new lyric syllable starts a fresh beam group on
                                // sung staves (LilyPond auto-beam-engraver.cc).
                                // The tick set is precomputed once per staff/measure.
                                if syllabic_beams
                                    && staff_syll_start_ticks.binary_search(&tick).is_ok()
                                    && matches!(
                                        chord_event.beam_mode,
                                        BeamMode::Mid
                                            | BeamMode::End
                                            | BeamMode::Begin16
                                            | BeamMode::Begin32
                                    )
                                {
                                    chord_event.beam_mode = BeamMode::Begin;
                                }
                                prev_beam.push((voice, duration_ticks(duration, cr.duration.dots)));
                            }
                            chord_event.trill_cue = trill_cue;
                            events.push(chord_event);
                        }
                        ChordRestKind::Rest(_) => {
                            let mut rest = Atom::at_segment(
                                x,
                                AtomKind::Rest {
                                    duration,
                                    dots: cr.duration.dots,
                                    // `Rest::isFullMeasureRest()` centres a
                                    // measure rest in the free space after the
                                    // header (`measurelayout.cpp:1473-1482,
                                    // :1501-1514`). A dotted whole written in
                                    // a 12/8 measure (private score, S A staff)
                                    // also fills the whole measure: the 4.7.4
                                    // SVG centres it, so treat it the same way
                                    // instead of leaving it on the time sig.
                                    measure: cr.duration.kind == DurationType::Measure
                                        || cr.duration.ticks() == measure.len,
                                },
                                seg,
                            );
                            rest.voice = track;
                            rest.measure = measure.number;
                            rest.id =
                                NoteIdentity::note(ordinal, staff_raw, track as u8, chord_rank, 0);
                            rest.beams = duration.saturating_sub(4);
                            rest.tick = tick;
                            // // Port of `ChordRest::ticks()` on a measure
                            // rest: MuseScore sets its duration to the whole
                            // measure (`Measure::cmdMeasureRest`,
                            // `measure.cpp:1902-1914`), so it is the measure
                            // length, not a whole note (in 12/8, 2880).
                            rest.ticks = if cr.duration.kind == DurationType::Measure {
                                measure.len.ticks(1920) as i32
                            } else {
                                duration_ticks(duration, cr.duration.dots)
                            };
                            let prev = prev_beam
                                .iter()
                                .rev()
                                .find(|(voice, _)| *voice == track)
                                .map_or(0, |&(_, ticks)| ticks);
                            let beats = beat_subdivisions
                                .iter()
                                .find(|(track_voice, _)| *track_voice == track)
                                .map_or(&[][..], |(_, beats)| beats.as_slice());
                            let minimum = subdivision_min(time_denominator, tick, beats);
                            rest.beam_explicit = cr.engraving.beam_mode != BeamMode::Auto;
                            rest.beam_mode = beam_mode_for(
                                cr.engraving.beam_mode,
                                true,
                                (duration, cr.duration.dots),
                                tick,
                                prev,
                                &groups,
                                minimum,
                            );
                            prev_beam.push((track, duration_ticks(duration, cr.duration.dots)));
                            rest.beam_start = cr.engraving.beam_start;
                            rest.beam_dir = cr.engraving.beam_direction;
                            rest.tuplets = tuplet_chain(score, cr.tuplet);
                            rest.lyrics = cr
                                .lyrics
                                .iter()
                                .map(|lyric| LyricAtom {
                                    verse: lyric.verse,
                                    text: lyric.text.clone(),
                                    stanza: lyric.stanza.clone(),
                                    syllabic: lyric.syllabic,
                                    placement: lyric.placement,
                                    melisma: lyric.melisma.is_some_and(|ticks| !ticks.is_zero()),
                                    melisma_end: lyric.melisma.and_then(|ticks| {
                                        melisma_end(
                                            score,
                                            Track::new(score.staves[staff_index].id, track as u8),
                                            measure_index,
                                            segment_number,
                                            ticks,
                                        )
                                    }),
                                })
                                .collect();
                            events.push(rest);
                        }
                    }
                }
                // // Port of `ChordLayout::layoutChords1`
                // (`chordlayout.cpp:2228-2290`): resolve unison and second
                // collisions between the up- and down-stem voices of this
                // segment. All voices keep their shared segment x, and only
                // the colliding chord's notehead/stem is shifted.
                let mut colliding: alloc::vec::Vec<(usize, CollisionChord)> =
                    alloc::vec::Vec::new();
                for (index, event) in events.iter().enumerate().skip(segment_start) {
                    if let Some(chord) = &event.chord {
                        // A moved chord collides with the voices of the staff
                        // it is drawn on (`cross_staff::resolve`).
                        if chord.grace || event.staff_move != 0 {
                            continue;
                        }
                        colliding.push((index, collision_chord(chord)));
                    }
                }
                let info: alloc::vec::Vec<_> = colliding.iter().map(|&(_, chord)| chord).collect();
                let offsets = voice_collision_offsets(&info, strokes);
                let unison_shared = shared_unison(&info);
                for ((index, _), offset) in colliding.iter().zip(offsets.iter()) {
                    if *offset != 0 {
                        events[*index].x += *offset;
                        // `ChordLayout::fillShape` (`chordlayout.cpp:3283-3298,
                        // 3352-3469`) stores the *offset* head in the segment
                        // shape: it reaches further right at its own height,
                        // against what follows and against the bar line.
                        let voice = events[*index].voice;
                        for shape in current_shapes.iter_mut().filter(|s| s.0 == voice) {
                            shape.2 += *offset;
                            max_ink_right = max_ink_right.max(shape.2);
                        }
                    }
                    // Shared unison: the down-stem voice's head (and dot) are
                    // already drawn by the up-stem voice, so suppress them here.
                    // `chordlayout.cpp:1946-2004` (`shareHeads`).
                    // With a hidden head there is nothing to suppress: its
                    // dots are not drawn and the visible chord keeps its own.
                    if unison_shared && !info.iter().any(|chord| chord.hidden) {
                        if let Some(chord) = events[*index].chord.as_mut() {
                            if !chord.stem_up {
                                chord.shared_head = true;
                            }
                        }
                    }
                }
                // Dots decide their vertical space before the accidentals
                // stack on the chord shape: `ChordLayout::layoutChords3`
                // runs inside `calculateChordOffsets`, before
                // `AccidentalsLayout::layoutAccidentals`
                // (`chordlayout.cpp:1814, 2262-2295`).
                crate::dot_position::resolve(
                    &mut events[segment_start..],
                    score,
                    measure,
                    staff_index,
                );
                // // Port of `ChordLayout::layoutChords1`
                // (`chordlayout.cpp:2262-2295`): the chords of every voice of
                // the staff stack their accidentals together, after their
                // offsets; grace chords one by one.
                let found = {
                    let chords: Vec<(i32, &ChordAtom)> = colliding
                        .iter()
                        .zip(&offsets)
                        .filter_map(|(&(index, _), &offset)| {
                            events[index].chord.as_ref().map(|chord| (offset, chord))
                        })
                        .collect();
                    crate::accidentals::positions(&chords, style)
                };
                for (&(index, _), positions) in colliding.iter().zip(&found) {
                    if let Some(chord) = events[index].chord.as_mut() {
                        crate::accidentals::apply(chord, positions);
                    }
                }
                for event in events.iter_mut().skip(segment_start) {
                    if let Some(chord) = event.chord.as_mut().filter(|chord| chord.grace) {
                        let found = crate::accidentals::positions(&[(0, chord)], style);
                        crate::accidentals::apply(chord, &found[0]);
                    }
                }
                // `ParenthesisLayout::layoutChordParentheses`
                // (`parenthesislayout.cpp:65-87`): the notehead parentheses
                // are laid out after the accidentals and dots, then added to
                // the chord's spacing shape at its left and right edges.
                for event in events.iter_mut().skip(segment_start) {
                    let Some(chord) = event.chord.as_ref() else {
                        continue;
                    };
                    let parens = crate::parenthesis::layout_chord_parentheses(
                        chord,
                        event.voice as u8,
                        style,
                        bracketed_accidental_padding,
                    );
                    if parens.is_empty() {
                        continue;
                    }
                    let offset = event.x - x;
                    let Some(chord) = event.chord.as_mut() else {
                        continue;
                    };
                    chord.note_parens = parens;
                    if event.grace || event.staff_move != 0 {
                        continue;
                    }
                    if let Some(right) = crate::parenthesis::right_rects(chord, offset)
                        .into_iter()
                        .map(|rect| rect.right)
                        .max()
                    {
                        for shape in current_shapes
                            .iter_mut()
                            .filter(|shape| shape.0 == event.voice)
                        {
                            shape.2 = shape.2.max(right);
                        }
                        max_ink_right = max_ink_right.max(right);
                    }
                }
                // `TLayout::layoutOrnamentCueNote` (`tlayout.cpp:4256-4268`)
                // compares the cue shape with every chord of the segment.
                if events[segment_start..]
                    .iter()
                    .any(|event| event.trill_cue.is_some())
                {
                    let segment_chords: Vec<(ChordAtom, u8)> = events[segment_start..]
                        .iter()
                        .filter_map(|event| {
                            let chord = event.chord.as_ref()?;
                            (!event.grace && event.staff_move == 0)
                                .then(|| (chord.clone(), event.voice as u8))
                        })
                        .collect();
                    let refs: Vec<(&ChordAtom, u8)> = segment_chords
                        .iter()
                        .map(|(chord, voice)| (chord, *voice))
                        .collect();
                    for event in events[segment_start..].iter_mut() {
                        if let Some(cue) = event.trill_cue.as_mut() {
                            crate::trill_cue_note::place_against_segment(
                                cue,
                                event.voice as u8,
                                &refs,
                                style,
                                bracketed_accidental_padding,
                            );
                        }
                    }
                }
                // A cue note is part of its segment's shape
                // (`dom/segment.cpp:2741-2756`, `ChordLayout::fillShape`).
                if !last_cue_shapes.is_empty() {
                    let offset_flags = crate::rests::plan_voice_offsets(
                        &events
                            .iter()
                            .enumerate()
                            .map(|(index, event)| (index as i32, event))
                            .collect::<Vec<_>>(),
                    );
                    let mut current_shape: Vec<crate::trill_cue_note::Shape> = Vec::new();
                    for (index, event) in events[segment_start..].iter().enumerate() {
                        if event.grace || event.staff_move != 0 {
                            continue;
                        }
                        if let Some(chord) = event.chord.as_ref() {
                            current_shape.extend(crate::trill_cue_note::chord_shape(
                                chord,
                                event.voice as u8,
                                style,
                                bracketed_accidental_padding,
                            ));
                        } else if matches!(event.kind, AtomKind::Rest { .. }) {
                            let offset_voices = offset_flags
                                .get(segment_start + index)
                                .copied()
                                .unwrap_or(event.voice > 0);
                            current_shape.extend(crate::trill_cue_note::rest_shape(
                                event,
                                offset_voices,
                                event.voice as u8,
                                style,
                            ));
                        }
                    }
                    if !current_shape.is_empty() {
                        for (last_seg, last_x, profile) in &last_cue_shapes {
                            if let Some(needed) = crate::trill_cue_note::min_horizontal_distance(
                                profile,
                                &current_shape,
                                false,
                                style,
                            ) {
                                min_deficit = min_deficit.max(needed - (x - *last_x));
                                reserve_minimum(
                                    &mut segment_minima,
                                    &segment_bases,
                                    x,
                                    *last_seg,
                                    seg,
                                    needed,
                                );
                            }
                        }
                    }
                    last_cue_shapes.clear();
                }
                // One spring per segment, as `justifySystem` collects one
                // `Spring` per ChordRest segment (`horizontalspacing.cpp:
                // 198-209`), not one per voice sharing that segment.
                spring += if mm_stretch > 0 {
                    mm_stretch
                } else {
                    seg_stretch
                };
                let lyric_shapes = if LYRIC_SHAPE_SPACING {
                    lyric_shape_widths(&events[segment_start..], metrics.lyric_em)
                } else {
                    Vec::new()
                };
                // A chord symbol is left aligned on its segment, so its ink
                // reaches `width` to the right of the segment base. Compute
                // the demand from the em the page will draw before reserving
                // any width, just as the lyric shapes above are measured at
                // the drawn lyric em.
                let harmony_width = if metrics.harmony_spacing {
                    harmony_annotation_width(segment, metrics.harmony_em)
                } else {
                    0
                };
                // Fretboard diagram shape in the segment
                // (`horizontalspacing.cpp:1700-1712` isAlwaysKernable,
                // `paddingtable.cpp:185-187`). Its left side spaces against
                // the preceding notes, its right side widens the segment.
                let first_event = events[segment_start..]
                    .iter()
                    .find(|event| event.segment == seg);
                let head_width = first_event
                    .map(placement_head_width)
                    .unwrap_or_else(|| glyph_width("noteheadBlack"));
                let mut diagram_extents: Vec<crate::fret_diagram::Extent> = Vec::new();
                for annotation in &segment.annotations {
                    if let Annotation::Harmony(harmony) = &annotation.annotation {
                        if let Some(diagram) = &harmony.fret_diagram {
                            if let Some(extent) =
                                crate::fret_diagram::extent(diagram, style, head_width)
                            {
                                diagram_extents.push(extent);
                            }
                        }
                    }
                }
                if let Some(right) = diagram_extents.iter().map(|extent| extent.right).max() {
                    max_segment_width = max_segment_width.max(right + SP / 10);
                }
                // // Port of `TLayout::layoutGraceNotesGroup`: the group is
                // part of the segment shape, so the segment moves right until
                // the leftmost grace note clears what precedes it.
                let graces = crate::grace::place(
                    &mut events[segment_start..],
                    x,
                    bracketed_accidental_padding,
                    style,
                    strokes,
                    |voice| {
                        beamed_for_segment
                            .get(voice as usize)
                            .is_some_and(|flags| flags[segment_number])
                    },
                );
                for grace in &graces {
                    if follows_bar_line {
                        // Without grace notes the first note sits
                        // `bar_note_distance` after the barrier.
                        min_deficit = min_deficit.max(
                            grace.bar_padding(bar_note_distance) + grace.extent - bar_note_distance,
                        );
                    }
                    for (last_track, last_segment, last_x, last_ink, last_rest, last_lines) in
                        &last_cr_shapes
                    {
                        let kerns = *last_track != grace.voice
                            && !*last_rest
                            && !grace.lines.iter().any(|line| {
                                last_lines
                                    .iter()
                                    .any(|previous| (line - previous).abs() <= 2)
                            });
                        if kerns {
                            continue;
                        }
                        let needed = last_ink + grace.previous_padding(*last_rest) + grace.extent;
                        min_deficit = min_deficit.max(needed - (x - last_x));
                        reserve_minimum(
                            &mut segment_minima,
                            &segment_bases,
                            x,
                            *last_segment,
                            seg,
                            needed,
                        );
                    }
                }
                // The arpeggio is part of its chord's shape
                // (`chordlayout.cpp:3404-3410`).
                let arpeggios: Vec<(u32, i32, Vec<i32>)> = events[segment_start..]
                    .iter()
                    .filter_map(|event| {
                        let extent =
                            crate::arpeggios::extent(event, bracketed_accidental_padding, strokes)?;
                        let chord = event.chord.as_ref()?;
                        let lines = chord.notes.iter().map(|note| note.line).collect();
                        Some((event.voice, extent, lines))
                    })
                    .collect();
                for (voice, extent, lines) in &arpeggios {
                    if let Some(delta) = header_arpeggio_delta {
                        // After a header the chord origin sits at the note
                        // padding; the arpeggio left edge needs its own
                        // header -> ARPEGGIO padding plus its extent.
                        min_deficit = min_deficit.max(extent + delta);
                    } else if follows_bar_line {
                        min_deficit = min_deficit
                            .max(crate::arpeggios::BAR_PADDING + extent - bar_note_distance);
                    }
                    for (last_track, last_segment, last_x, last_ink, last_rest, last_lines) in
                        &last_cr_shapes
                    {
                        let kerns = last_track != voice
                            && !*last_rest
                            && !lines.iter().any(|line| {
                                last_lines
                                    .iter()
                                    .any(|previous| (line - previous).abs() <= 2)
                            });
                        if kerns {
                            continue;
                        }
                        let padding = if *last_rest {
                            crate::arpeggios::REST_PADDING
                        } else {
                            crate::arpeggios::NOTE_PADDING
                        };
                        let needed = last_ink + padding + extent;
                        min_deficit = min_deficit.max(needed - (x - last_x));
                        reserve_minimum(
                            &mut segment_minima,
                            &segment_bases,
                            x,
                            *last_segment,
                            seg,
                            needed,
                        );
                    }
                }
                let dot_note_distance = (style.dot_note_distance_sp * SP as f64) as i32;
                let dot_dot_distance = (style.dot_dot_distance_sp * SP as f64) as i32;
                let chordline_params = |event: &Atom| crate::chord_lines::Params {
                    up: event.chord.as_ref().is_some_and(|chord| chord.stem_up),
                    bracket_padding: bracketed_accidental_padding,
                    dot_note_distance,
                    dot_dot_distance,
                    spatium_mm: style.spatium_mm,
                    strokes,
                };
                // Port of `minHorizontalDistance`
                // (`horizontalspacing.cpp:1216-1283`) for the accidentals of
                // this segment, against each voice's previous shape.
                let lefts: Vec<_> = events[segment_start..]
                    .iter()
                    .filter(|event| !event.grace && event.staff_move == 0)
                    .flat_map(|event| {
                        crate::side_shapes::accidental_rects(
                            event,
                            event.x - x,
                            bracketed_accidental_padding,
                        )
                    })
                    .collect();
                for (_, last_segment, last_x, parts) in &last_parts {
                    let Some(needed) = crate::side_shapes::distance(parts, &lefts) else {
                        continue;
                    };
                    min_deficit = min_deficit.max(needed - (x - last_x));
                    reserve_minimum(
                        &mut segment_minima,
                        &segment_bases,
                        x,
                        *last_segment,
                        seg,
                        needed,
                    );
                }
                // Fretboard diagram left side against the previous segment's
                // right side (`paddingtable.cpp:185-187`, default 0.1 sp).
                for extent in &diagram_extents {
                    if extent.left >= 0 {
                        continue;
                    }
                    for (_, last_segment, last_x, parts) in &last_parts {
                        let needed = parts
                            .iter()
                            .filter(|part| {
                                part.bottom + SP / 20 > extent.top
                                    && part.top < extent.bottom + SP / 20
                            })
                            .map(|part| part.right - extent.left + SP / 10)
                            .max();
                        let Some(needed) = needed else { continue };
                        min_deficit = min_deficit.max(needed - (x - last_x));
                        reserve_minimum(
                            &mut segment_minima,
                            &segment_bases,
                            x,
                            *last_segment,
                            seg,
                            needed,
                        );
                    }
                }
                // The left notehead parentheses are part of the segment's
                // left side (`ParenthesisLayout::layoutChordParentheses`,
                // `parenthesislayout.cpp:65-87`).
                let paren_lefts: Vec<_> = events[segment_start..]
                    .iter()
                    .filter(|event| !event.grace && event.staff_move == 0)
                    .flat_map(|event| {
                        event
                            .chord
                            .as_ref()
                            .map(|chord| crate::parenthesis::left_rects(chord, event.x - x))
                            .unwrap_or_default()
                    })
                    .collect();
                if !paren_lefts.is_empty() {
                    for (_, last_segment, last_x, parts) in &last_parts {
                        let Some(needed) =
                            crate::side_shapes::distance_paren_left(parts, &paren_lefts, style)
                        else {
                            continue;
                        };
                        min_deficit = min_deficit.max(needed - (x - last_x));
                        reserve_minimum(
                            &mut segment_minima,
                            &segment_bases,
                            x,
                            *last_segment,
                            seg,
                            needed,
                        );
                    }
                }
                // A chord line is in the segment's shape too
                // (`chordlayout.cpp:299-310, 682-692`; `segment.cpp:2583-2720`):
                // its left side spaces against the previous segment's right
                // shape, and a previous right chord line kerns against the
                // current chord's left shape.
                let chord_left_rects: Vec<(u32, crate::accidentals::Rect)> = events
                    [segment_start..]
                    .iter()
                    .filter(|event| !event.grace && event.staff_move == 0)
                    .filter_map(|event| {
                        let params = chordline_params(event);
                        crate::chord_lines::left_rect(event, event.x - x, &params)
                            .map(|rect| (event.voice, rect))
                    })
                    .collect();
                let previous_has_chordline = last_parts
                    .iter()
                    .any(|(_, _, _, parts)| parts.iter().any(|part| part.chordline));
                if !chord_left_rects.is_empty() || previous_has_chordline {
                    for event in events[segment_start..]
                        .iter()
                        .filter(|event| !event.grace && event.staff_move == 0)
                    {
                        let offset = event.x - x;
                        let params = chordline_params(event);
                        if let Some(rect) = crate::chord_lines::left_rect(event, offset, &params) {
                            for (last_voice, last_segment, last_x, parts) in &last_parts {
                                let same_voice = *last_voice == event.voice;
                                let Some(needed) = crate::side_shapes::distance_chordline(
                                    parts,
                                    core::slice::from_ref(&rect),
                                    same_voice,
                                ) else {
                                    continue;
                                };
                                min_deficit = min_deficit.max(needed - (x - *last_x));
                                reserve_minimum(
                                    &mut segment_minima,
                                    &segment_bases,
                                    x,
                                    *last_segment,
                                    seg,
                                    needed,
                                );
                            }
                        }
                        if !previous_has_chordline {
                            continue;
                        }
                        let shapes = crate::chord_lines::shape_rects(event, offset, &params);
                        if shapes.is_empty() {
                            continue;
                        }
                        for (last_voice, last_segment, last_x, parts) in &last_parts {
                            if !parts.iter().any(|part| part.chordline) {
                                continue;
                            }
                            let chord_parts: Vec<_> = parts
                                .iter()
                                .copied()
                                .filter(|part| part.chordline)
                                .collect();
                            let same_voice = *last_voice == event.voice;
                            let Some(needed) = crate::side_shapes::distance_chordline(
                                &chord_parts,
                                &shapes,
                                same_voice,
                            ) else {
                                continue;
                            };
                            min_deficit = min_deficit.max(needed - (x - *last_x));
                            reserve_minimum(
                                &mut segment_minima,
                                &segment_bases,
                                x,
                                *last_segment,
                                seg,
                                needed,
                            );
                        }
                    }
                }
                // The first note of a measure sits `barAccidentalDistance`
                // after its leftmost sign instead of `barNoteDistance` after
                // its head (`horizontalspacing.cpp:1185-1215`).
                if follows_bar_line && graces.is_empty() {
                    // After a system header the header gap owns the first
                    // chord's left distance; the barline formula below is
                    // only the bar-line case (the existing accidental path is
                    // kept as it was).
                    let min_acc = lefts
                        .iter()
                        .chain(if header_before.is_none() {
                            paren_lefts.iter()
                        } else {
                            [].iter()
                        })
                        .map(|rect| rect.left)
                        .min();
                    let min_chord = chord_left_rects.iter().map(|(_, rect)| rect.left).min();
                    if let Some(left) = min_acc {
                        min_deficit =
                            min_deficit.max(bar_accidental_distance - left - bar_note_distance);
                    }
                    if let Some(left) = min_chord {
                        // `shape.left()` is positive in MuseScore
                        // (`shape.cpp:308-318`); L is the chord line's reach
                        // left of the segment. Against a bar line the
                        // `BAR_LINE` -> `CHORDLINE` padding is 0.65 sp
                        // (`paddingtable.cpp:194-195`); after a system header
                        // the floor `absoluteMinHeaderDist` 1.5 sp applies and
                        // the chordline padding column is 0.35 sp
                        // (`horizontalspacing.cpp:1346-1362`,
                        // `paddingtable.cpp:190-193`).
                        let reach = -left;
                        let extra = if let Some(is_time) = header_before {
                            let header_gap =
                                header_layout::header_exception_gap(is_time, &header_style);
                            (reach + 3 * SP / 2 - header_gap).max(0)
                        } else {
                            (reach + crate::chord_lines::BARLINE_PADDING - bar_note_distance).max(0)
                        };
                        min_deficit = min_deficit.max(extra);
                    }
                }
                let mut right_finish: Option<(PendingRightAligned, i32)> = None;
                if let Some(pending) = pending_right.take() {
                    let lefts = crate::right_aligned::following_left_parts(
                        &events[segment_start..],
                        x,
                        bracketed_accidental_padding,
                        strokes,
                    );
                    let d = crate::right_aligned::to_following(
                        &pending.box_,
                        &lefts,
                        header_style.clef_key_right_margin,
                        style,
                    );
                    min_deficit = min_deficit.max(pending.right + d - x);
                    right_finish = Some((pending, d));
                }
                if min_deficit > 0 {
                    if let Some(base) = segment_bases.last_mut() {
                        apply_segment_reserve(
                            &mut x,
                            base,
                            &mut events,
                            &mut directions,
                            ordinal,
                            seg,
                            min_deficit,
                        );
                    }
                }
                if let Some((pending, d)) = right_finish {
                    let s_final = x;
                    pending
                        .target
                        .place(s_final - d, &pending.box_, &mut events, &mut directions);
                    if let Some(base) = segment_bases.get_mut(usize::from(pending.segment)) {
                        *base = s_final;
                    }
                    let needed = (pending.right - pending.previous.x) + d;
                    reserve_minimum(
                        &mut segment_minima,
                        &segment_bases,
                        s_final,
                        pending.previous.segment,
                        pending.segment,
                        needed,
                    );
                }
                for (track_key, segment, ink, rest, lines) in current_shapes {
                    if let Some(shape) =
                        last_cr_shapes.iter_mut().find(|shape| shape.0 == track_key)
                    {
                        *shape = (track_key, segment, x, ink, rest, lines);
                    } else {
                        last_cr_shapes.push((track_key, segment, x, ink, rest, lines));
                    }
                }
                if events[segment_start..]
                    .iter()
                    .any(|event| event.trill_cue.is_some())
                {
                    let mut profile = Vec::new();
                    for event in &events[segment_start..] {
                        if let Some(cue) = &event.trill_cue {
                            profile.extend(crate::trill_cue_note::segment_profile(
                                cue,
                                event.x - x,
                                event.voice as u8,
                                bracketed_accidental_padding,
                                strokes,
                            ));
                        }
                    }
                    last_cue_shapes.push((seg, x, profile));
                }
                let mut parts_now: Vec<(u32, Vec<crate::side_shapes::Part>)> = Vec::new();
                for event in &events[segment_start..] {
                    if event.grace || event.staff_move != 0 {
                        continue;
                    }
                    let flagged = event.beams > 0
                        && !beamed_for_segment
                            .get(event.voice as usize)
                            .and_then(|flags| flags.get(segment_number))
                            .copied()
                            .unwrap_or(false);
                    let offset = event.x - x;
                    let mut parts =
                        crate::side_shapes::right_parts(event, offset, flagged, style, strokes);
                    if event.chord_line.is_some() {
                        let params = chordline_params(event);
                        if let Some(part) = crate::chord_lines::right_part(event, offset, &params) {
                            parts.push(part);
                        }
                    }
                    match parts_now.iter_mut().find(|now| now.0 == event.voice) {
                        Some(now) => now.1.extend(parts),
                        None => parts_now.push((event.voice, parts)),
                    }
                }
                for (voice, parts) in parts_now {
                    let now = (voice, seg, x, parts);
                    match last_parts.iter_mut().find(|last| last.0 == voice) {
                        Some(last) => *last = now,
                        None => last_parts.push(now),
                    }
                }
                let is_last_cr = last_cr_segment == Some(segment_number);
                let mut final_width = if is_last_cr {
                    max_segment_width - current_segment_shape_left
                } else {
                    max_segment_width
                };
                if is_last_cr {
                    let mut shape_min = 0;
                    // `max_ink_right` is the chord's ink right edge; the
                    // bar-line padding is measured from the ink edge itself
                    // (`paddingtable.cpp`: NOTE→BAR_LINE = `noteBarDistance`).
                    shape_min = shape_min.max(max_ink_right + note_bar_distance);
                    // `paddingtable.cpp:207-211` fills the Lyrics row (and
                    // column) with `lyricsMinDistance`, so the last syllable
                    // must clear the bar line by that much. MuseScore centres
                    // the syllable's ink on the notehead (`lyricsAlign`), i.e.
                    // `SP / 2 + width / 2` after the segment's base x.
                    let lyric_pad =
                        ((style.lyrics_min_distance_sp * SP as f64) as i32).max(SP / 10);
                    let mut text_min = 0;
                    for (_, width, _, _, _) in &lyric_shapes {
                        let demand = SP / 2 + *width / 2 + lyric_pad;
                        shape_min = shape_min.max(demand);
                        text_min = text_min.max(demand);
                    }
                    // The last label must clear the bar line by the same
                    // written distance as two consecutive labels: the ink
                    // starts at the segment x, not centred on the notehead.
                    shape_min = shape_min.max(harmony_width + metrics.harmony_distance);
                    text_min = text_min.max(harmony_width + metrics.harmony_distance);
                    final_width = final_width.max(shape_min);
                    // The trailing span (last base to the measure end) may lose
                    // its spring but never this shape demand.
                    if let Some(minimum) = segment_minima.get_mut(segment_number) {
                        *minimum = (*minimum).max(shape_min);
                    }
                    if let Some(minimum) = segment_text_minima.get_mut(segment_number) {
                        *minimum = (*minimum).max(text_min);
                    }
                }
                // // Port of `spaceAgainstPreviousSegments` (`horizontalspacing.cpp:
                // 347-417`, `1216-1266`): the syllable distance is a minimum
                // between the *notes* carrying two neighbouring syllables,
                // even when other segments lie between them. The x used here
                // is the segment position itself, the value the shortfall
                // shifts: anchoring the chain on the drawn event x counted
                // the shift of the previous segment twice (or missed it) and
                // let two syllables touch. The shortfall moves this segment,
                // its events and everything after it, so it is one width in
                // the natural measure, read by both breaking and
                // justification; several verses take the maximum, not a sum.
                // A stanza label carried by this syllable extends its shape to
                // the left, so its width is part of the demand (`lyricslayout
                // .cpp:56-170`, `horizontalspacing.cpp:1216-1266`).
                // One reserve pass per segment: lyric shapes, chord symbols
                // and note widths each state a demand; only the largest is
                // applied, once, to the segment base, events and annotations.
                // Applying them in sequence left `prev_lyrics` stale by the
                // harmony shift and stuck consecutive syllables together.
                let mut lyric_deficit = 0;
                let mut updates: Vec<(usize, i32, LyricsSyllabic, i32)> = Vec::new();
                if LYRIC_SHAPE_SPACING {
                    for (verse, width, extra, syllabic, _lyric_x) in lyric_shapes {
                        if prev_lyrics.len() <= verse {
                            prev_lyrics.resize(verse + 1, None);
                        }
                        if let Some((
                            previous_x,
                            previous_width,
                            previous_syllabic,
                            previous_segment,
                        )) = prev_lyrics[verse]
                        {
                            // A stanza label hangs to the left of this
                            // syllable, so the previous syllable must clear
                            // that extra reach as well as the syllable itself.
                            let needed = lyric_pair_distance(
                                previous_syllabic,
                                previous_width,
                                width,
                                style,
                                metrics.text_size_scale,
                                metrics.lyric_em,
                            ) + extra;
                            let have = measure_origin + x - previous_x;
                            // Incompressible distance of the pair: its ink
                            // plus at least one staff space. The natural
                            // layout only asks for the 0.6 sp word gap
                            // (`LYRIC_WORD_SPACE`), which a squeezed system
                            // may not give up: it already sits at that gap,
                            // while an unsqueezed system is stretched and
                            // keeps a full space (deliberate departure from
                            // MuseScore, like the squeeze itself). Reserve the
                            // full space from the start: a system that is
                            // neither stretched nor squeezed (an unjustified
                            // last system) would otherwise draw two words at
                            // the bare 0.6 sp gap, which reads as one word
                            // ("We shall", Once in royal David's city).
                            let incompressible =
                                needed.max((previous_width + width) / 2 + extra + SP);
                            lyric_deficit = lyric_deficit.max(incompressible - have);
                            // The syllable ink and its minimum padding are not
                            // squeezable: only the spans' duration spring is.
                            // A pair does not stop at a measure boundary (the
                            // system spaces its segments together), but the
                            // span table is per measure: anchor a crossing
                            // pair at the start of this measure, or on the
                            // previous measure's trailing span when the
                            // syllable opens it.
                            if previous_x >= measure_origin {
                                reserve_text(
                                    &mut segment_minima,
                                    &mut segment_text_minima,
                                    &segment_bases,
                                    x,
                                    previous_segment,
                                    seg,
                                    incompressible,
                                );
                            } else if seg > 0 {
                                reserve_text(
                                    &mut segment_minima,
                                    &mut segment_text_minima,
                                    &segment_bases,
                                    x,
                                    0,
                                    seg,
                                    incompressible,
                                );
                            } else if let Some(previous) = atoms.last_mut() {
                                let last = previous.segment_bases.len().saturating_sub(1);
                                reserve_text(
                                    &mut previous.segment_minima,
                                    &mut previous.segment_text_minima,
                                    &previous.segment_bases,
                                    previous.width,
                                    last as u16,
                                    last as u16 + 1,
                                    incompressible,
                                );
                            }
                        }
                        updates.push((verse, width, syllabic, x));
                    }
                }
                let harmony_deficit = harmony_reserve_deficit(
                    x,
                    last_text[1],
                    harmony_width,
                    metrics.harmony_distance,
                    measure_origin,
                );
                let deficit = lyric_deficit.max(harmony_deficit);
                if let Some(base) = segment_bases.last_mut() {
                    apply_segment_reserve(
                        &mut x,
                        base,
                        &mut events,
                        &mut directions,
                        ordinal,
                        seg,
                        deficit,
                    );
                }
                for (verse, width, syllabic, lyric_x) in updates {
                    prev_lyrics[verse] =
                        Some((measure_origin + lyric_x + deficit, width, syllabic, seg));
                }
                if harmony_width > 0 {
                    let needed = last_text[1].1 + metrics.harmony_distance + 128;
                    if last_text[1].1 > 0 {
                        reserve_text_across(
                            &mut segment_minima,
                            &mut segment_text_minima,
                            &segment_bases,
                            x,
                            seg,
                            last_harmony,
                            measure_index,
                            atoms.last_mut(),
                            needed,
                        );
                    }
                    last_text[1] = (measure_origin + x, harmony_width);
                    last_harmony = Some((measure_index, seg));
                    measure_harmony = Some((x, harmony_width));
                }
                x += final_width;
                header_arpeggio_delta = None;
                follows_bar_line = false;
                continue;
            }

            if let Some(pending) = pending_right.take() {
                finish_pending_right_fallback(
                    pending,
                    &mut x,
                    &mut events,
                    &mut directions,
                    &mut segment_bases,
                    &mut segment_minima,
                );
            }
            for (track, item) in segment
                .iter_elements()
                .filter(|(track, _)| segment_staff(*track))
            {
                match item {
                    // The header pass already drew the `HeaderClef` segment;
                    // an unchanged `HeaderClef` (or a `Clef` sitting at the
                    // measure start, where the model has no measure-relative
                    // segment) is not a change and must not be drawn again (an
                    // imported `<attributes>` in every measure is the common
                    // case). A `Clef` segment strictly inside or at the end of
                    // the measure is drawn even when its value repeats: no
                    // rule compares it with the preceding clef
                    // (`MeasureLayout::setClefSegVisibility`,
                    // `measurelayout.cpp:1751-1809`; `SegmentLayout::layoutItem`
                    // draws every `SegmentType::Clef` at `smallClefMag`,
                    // `segmentlayout.cpp:42-47`), except for redundant clefs of
                    // an imported MusicXML, whose source is tested by
                    // `repeated_clef::draws_repeated_clef` (commit fed070f8).
                    // A `Clef` segment on the same
                    // tick with another value is a segment of its own, after
                    // the header's key and time signatures (`SegmentType`
                    // order, `engraving/types/types.h`;
                    // `read400/measurerw.cpp:360-382`).
                    SegmentItem::Clef(new_clef) if segment.kind.is_clef_type() => {
                        let shown = shown_clef(*new_clef);
                        let unchanged = shown == clef;
                        let repeated_in_measure =
                            segment.kind == SegmentType::Clef && segment.tick > measure.start_tick;
                        let changed = !unchanged
                            || (repeated_in_measure
                                && crate::repeated_clef::draws_repeated_clef(score));
                        if changed && !(has_clef && segment.kind == SegmentType::HeaderClef) {
                            let name = clef_name(shown);
                            let at_start = segment.tick == measure.start_tick && !seen_chordrest;
                            let clef_x = if at_start && !first && !has_clef {
                                header_style.clef_left_margin
                            } else {
                                x + header_style.clef_left_margin
                            };
                            if at_start && !first && !has_clef && clef_x != x {
                                if let Some(base) = segment_bases.last_mut() {
                                    *base = clef_x;
                                }
                            }
                            let width = glyph_width(name) * SMALL_CLEF_MAG / 1024;
                            let next =
                                next_element_after(score, measure, segment_number, staff_index);
                            let gap = header_layout::after_clef_gap(next, &header_style);
                            let is_end = segment.tick > measure.start_tick
                                && segment.tick == measure.end_tick();
                            // Inside the measure, and at its end, the clef is
                            // right aligned: its right edge clears the
                            // previous shapes (`minHorizontalDistance`,
                            // `horizontalspacing.cpp:1216-1283`) and is then
                            // placed against the following segment
                            // (`moveRightAlignedSegments`, `:634-678`).
                            let mid = if segment.tick > measure.start_tick
                                && (segment.tick < measure.end_tick() || is_end)
                            {
                                let box_ = crate::clef_spacing::ClefBox::new(
                                    name,
                                    shown,
                                    true,
                                    style.musical_symbol_font_is_leland,
                                );
                                // A key or time signature at the measure end
                                // precedes the clef (`SegmentType` order,
                                // `dom/segment.h:41-77`) and its shape is part
                                // of the previous shapes (`Segment::
                                // createShape`, `horizontalspacing.cpp:
                                // 327-412`).
                                let sign_previous: Vec<(u16, i32, Vec<crate::side_shapes::Part>)> =
                                    if is_end {
                                        events
                                            .iter()
                                            .filter(|event| {
                                                event.segment != u16::MAX
                                                    && event.segment < seg
                                                    && matches!(
                                                        event.kind,
                                                        AtomKind::KeySig { .. }
                                                            | AtomKind::TimeSig { .. }
                                                    )
                                                    && measure
                                                        .segments
                                                        .get(usize::from(event.segment))
                                                        .is_some_and(|previous| {
                                                            previous.tick == measure.end_tick()
                                                        })
                                            })
                                            .filter_map(|event| {
                                                let parts = crate::clef_spacing::sign_right_parts(
                                                    &event.kind,
                                                    style,
                                                );
                                                (!parts.is_empty()).then_some((
                                                    event.segment,
                                                    event.x,
                                                    parts,
                                                ))
                                            })
                                            .collect()
                                    } else {
                                        Vec::new()
                                    };
                                let previous = crate::right_aligned::from_previous(
                                    last_parts
                                        .iter()
                                        .map(|last| (last.0, last.1, last.2, last.3.as_slice()))
                                        .chain(sign_previous.iter().map(|(segment, x, parts)| {
                                            (0u32, *segment, *x, parts.as_slice())
                                        })),
                                    &box_,
                                    style,
                                );
                                // A mid-measure clef without any preceding
                                // shape keeps the historical sequential
                                // fallback; the end-of-measure clef is still
                                // right-aligned against the bar line.
                                if previous.is_some() || is_end {
                                    Some((box_, previous))
                                } else {
                                    None
                                }
                            } else {
                                None
                            };
                            if let Some((box_, previous)) = mid {
                                if let Some(pending) = pending_right.take() {
                                    finish_pending_right_fallback(
                                        pending,
                                        &mut x,
                                        &mut events,
                                        &mut directions,
                                        &mut segment_bases,
                                        &mut segment_minima,
                                    );
                                }
                                let origin = previous
                                    .as_ref()
                                    .map_or(0, |previous| previous.right - box_.right);
                                let event_index = events.len();
                                events.push(Atom::at_segment(
                                    origin,
                                    AtomKind::Clef {
                                        name,
                                        clef: shown,
                                        small: true,
                                    },
                                    seg,
                                ));
                                if is_end {
                                    // The following bar line fixes the clef's
                                    // x once the whole measure is laid out
                                    // (`moveRightAlignedSegments`,
                                    // `horizontalspacing.cpp:634-678`); the
                                    // cursor does not move for a right-aligned
                                    // segment (`:412`).
                                    pending_end_clef = Some(PendingEndRightAligned {
                                        segment: seg,
                                        target: RightTarget::Event(event_index),
                                        box_,
                                        previous,
                                        barline_padding: crate::clef_spacing::barline_padding(
                                            style, true,
                                        ),
                                    });
                                } else if let Some(previous) = previous {
                                    // `spaceAgainstPreviousSegments` raises
                                    // the cursor to a right-aligned segment's
                                    // x (`horizontalspacing.cpp:391-412`).
                                    x = x.max(previous.right);
                                    if let Some(base) = segment_bases.last_mut() {
                                        *base = x;
                                    }
                                    repeat_anchor = repeat_anchor.max(previous.right);
                                    pending_right = Some(PendingRightAligned {
                                        segment: seg,
                                        target: RightTarget::Event(event_index),
                                        box_,
                                        right: previous.right,
                                        previous,
                                        gap,
                                    });
                                }
                            } else {
                                events.push(Atom::at_segment(
                                    clef_x,
                                    AtomKind::Clef {
                                        name,
                                        clef: shown,
                                        small: true,
                                    },
                                    seg,
                                ));
                                header_arpeggio_delta = Some(0);
                                x = clef_x + width + gap;
                                repeat_anchor = repeat_anchor.max(clef_x + width);
                            }
                            // The clef now ends the header: the chord follows
                            // it, not the signature before it.
                            header_state = None;
                            if segment.tick == measure.end_tick() {
                                end_clef = Some(EndClef {
                                    segment: seg,
                                    show_courtesy: new_clef.show_courtesy,
                                });
                            }
                        }
                        clef = shown;
                        bottom = bottom_line_note(clef);
                        has_clef = true;
                    }
                    SegmentItem::KeySig(key) if segment.kind == SegmentType::KeySig && !has_key => {
                        let fifths =
                            (i32::from(written_fifths(key)) + key_shift).clamp(-7, 7) as i8;
                        // `prev_fifths` is already the transposed key in
                        // force: shifting it again drew naturals cancelling a
                        // key that was never there.
                        let previous = prev_fifths;
                        key_fifths = fifths;
                        prev_fifths = fifths;
                        accidental_state.set_key(fifths);
                        // An explicit key signature is always drawn, even
                        // when it repeats the key in force
                        // (`testMultiInstrumentPart3` measure 3): the
                        // layout loop of `MeasureLayout::addSystemHeader`
                        // keeps a non-generated `KeySig` segment
                        // (`measurelayout.cpp:2639-2651`) and `TLayout::
                        // layoutKeySig` draws `item->key()` (`tlayout.cpp:
                        // 3442`); only the cancellation naturals depend on a
                        // change (`key_naturals::Rule::plan`).
                        let naturals = key_rule.plan(previous, fifths);
                        // A key without any sign (C major, no naturals) is empty:
                        // it takes no room and leaves the header as it is.
                        // A hidden signature keeps its effect but no room.
                        let key_width =
                            if crate::invisible_items::hidden_signature_segment(score, segment) {
                                0
                            } else {
                                header_style.key_width(fifths, previous, naturals, clef)
                            };
                        let at_start =
                            segment.tick == measure.start_tick && !seen_chordrest && key_width > 0;
                        if segment.tick == measure.start_tick {
                            start_key = Some(StartKey {
                                segment: seg,
                                fifths,
                                prev_fifths: previous,
                                naturals,
                                clef,
                                show_courtesy: key.show_courtesy,
                                hidden: !key.visible,
                            });
                        }
                        let key_x = if at_start {
                            if let Some((right, is_time, is_key)) = header_state {
                                if is_time {
                                    right + header_style.key_timesig_distance
                                } else if is_key {
                                    right + SP
                                } else {
                                    right + header_style.clef_key_distance
                                }
                            } else if first {
                                x
                            } else {
                                header_style.keysig_left_margin
                            }
                        } else {
                            x
                        };
                        if at_start && key_x != x {
                            if let Some(base) = segment_bases.last_mut() {
                                *base = key_x;
                            }
                            x = key_x;
                        }
                        if key.visible {
                            events.push(Atom::at_segment(
                                key_x,
                                AtomKind::KeySig {
                                    fifths,
                                    prev_fifths: previous,
                                    naturals,
                                    clef,
                                },
                                seg,
                            ));
                        }
                        if key_width > 0 {
                            repeat_anchor = repeat_anchor.max(key_x + key_width);
                            if at_start {
                                header_state = Some((key_x + key_width, false, true));
                                x = key_x + key_width;
                            } else {
                                let next =
                                    next_element_after(score, measure, segment_number, staff_index);
                                header_arpeggio_delta = Some(0);
                                x = key_x
                                    + key_width
                                    + header_layout::after_key_gap(next, &header_style);
                            }
                        }
                        has_key = true;
                    }
                    SegmentItem::TimeSig(time)
                        if segment.kind == SegmentType::TimeSig && !has_time =>
                    {
                        groups = BeamGroups::from_time_sig(time);
                        let numerator = u8::try_from(time.numerator).unwrap_or(4);
                        let denominator = u8::try_from(time.denominator).unwrap_or(4);
                        time_denominator = denominator;
                        if time_in_force != Some((numerator, denominator, time.kind)) {
                            let at_start = segment.tick == measure.start_tick && !seen_chordrest;
                            if segment.tick == measure.start_tick {
                                start_time = Some(StartTime {
                                    numerator,
                                    denominator,
                                    time_type: time.kind,
                                    show_courtesy: time.show_courtesy,
                                });
                            }
                            let hidden =
                                crate::invisible_items::hidden_signature_segment(score, segment);
                            let time_x = if at_start {
                                if let Some((right, is_time, is_key)) = header_state {
                                    if is_time {
                                        right + SP
                                    } else if is_key {
                                        right + header_style.key_timesig_distance
                                    } else {
                                        right + header_style.clef_timesig_distance
                                    }
                                } else if first {
                                    x
                                } else {
                                    header_style.timesig_left_margin
                                }
                            } else {
                                x
                            };
                            if at_start && !hidden && time_x != x {
                                if let Some(base) = segment_bases.last_mut() {
                                    *base = time_x;
                                }
                            }
                            if time.visible {
                                events.push(Atom::at_segment(
                                    time_x,
                                    AtomKind::TimeSig {
                                        numerator,
                                        denominator,
                                        time_type: time.kind,
                                    },
                                    seg,
                                ));
                            }
                            let width =
                                header_layout::time_sig_width(time.kind, numerator, denominator);
                            if !hidden {
                                repeat_anchor = repeat_anchor.max(time_x + width);
                            }
                            if hidden {
                            } else if at_start {
                                header_state = Some((time_x + width, true, false));
                                x = time_x + width;
                            } else {
                                let next =
                                    next_element_after(score, measure, segment_number, staff_index);
                                header_arpeggio_delta = Some(0);
                                x = time_x
                                    + width
                                    + header_layout::after_time_gap(next, &header_style);
                            }
                        }
                        time_in_force = Some((numerator, denominator, time.kind));
                        has_time = true;
                    }
                    // A `SegmentType::Breath` is right-aligned
                    // (`dom/segment.h:325`): its glyph hangs left of its
                    // segment x (`TLayout::layoutBreath`, `tlayout.cpp:1502`).
                    // A breath stored at the next measure's start tick is
                    // handled at this measure's end (`rw/read400/read400.cpp:
                    // 705-713`).
                    SegmentItem::Breath(breath)
                        if segment.kind == SegmentType::Breath
                            && !(measure_index > 0 && segment.tick == measure.start_tick) =>
                    {
                        header_arpeggio_delta = None;
                        let glyph = breath_glyph(breath.kind);
                        let box_ = crate::right_aligned::RightAlignedBox::breath(
                            glyph,
                            glyph.starts_with("caesura"),
                            breath.placement == Placement::Below,
                            track.voice(),
                        );
                        let previous = crate::right_aligned::from_previous(
                            last_parts
                                .iter()
                                .map(|last| (last.0, last.1, last.2, last.3.as_slice())),
                            &box_,
                            style,
                        );
                        let direction_index = directions.len();
                        let initial_x = previous.as_ref().map_or(x, |previous| previous.right);
                        directions.push(DirectionAtom {
                            kind: DirectionKind::Breath { glyph },
                            x: initial_x,
                            segment: seg,
                            tick: (segment.tick - measure.start_tick).ticks(1920) as i32,
                            placement: breath.placement,
                            measure: ordinal,
                            offset: None,
                            time: None,
                        });
                        if segment.tick == measure.end_tick() {
                            pending_end_breath = Some(PendingEndRightAligned {
                                segment: seg,
                                target: RightTarget::Direction(direction_index),
                                box_,
                                previous,
                                barline_padding: crate::right_aligned::breath_barline_padding(),
                            });
                        } else if let Some(previous) = previous {
                            if let Some(pending) = pending_right.take() {
                                finish_pending_right_fallback(
                                    pending,
                                    &mut x,
                                    &mut events,
                                    &mut directions,
                                    &mut segment_bases,
                                    &mut segment_minima,
                                );
                            }
                            // `spaceAgainstPreviousSegments` raises the
                            // cursor to the right-aligned segment's x
                            // (`horizontalspacing.cpp:391-412`).
                            x = x.max(previous.right);
                            if let Some(base) = segment_bases.last_mut() {
                                *base = x;
                            }
                            repeat_anchor = repeat_anchor.max(previous.right);
                            pending_right = Some(PendingRightAligned {
                                segment: seg,
                                target: RightTarget::Direction(direction_index),
                                box_,
                                right: previous.right,
                                previous,
                                gap: SP,
                            });
                        }
                    }
                    _ => {}
                }
            }
            // Header/bar-line segments advance `x` in the block above, so the
            // chord symbol's reserve must be applied *after* that: using the
            // entry x understated the distance to the next label by the whole
            // clef/key/header width ("DmEm" on the Mouette).
            if metrics.harmony_spacing {
                let width = harmony_annotation_width(segment, metrics.harmony_em);
                let deficit = harmony_reserve_deficit(
                    x,
                    last_text[1],
                    width,
                    metrics.harmony_distance,
                    measure_origin,
                );
                if let Some(base) = segment_bases.last_mut() {
                    apply_segment_reserve(
                        &mut x,
                        base,
                        &mut events,
                        &mut directions,
                        ordinal,
                        seg,
                        deficit,
                    );
                }
                if width > 0 {
                    let needed = last_text[1].1 + metrics.harmony_distance + 128;
                    if last_text[1].1 > 0 {
                        reserve_text_across(
                            &mut segment_minima,
                            &mut segment_text_minima,
                            &segment_bases,
                            x,
                            seg,
                            last_harmony,
                            measure_index,
                            atoms.last_mut(),
                            needed,
                        );
                    }
                    last_text[1] = (measure_origin + x, width);
                    last_harmony = Some((measure_index, seg));
                    measure_harmony = Some((x, width));
                }
            }
        }
        if let Some(pending) = pending_right.take() {
            finish_pending_right_fallback(
                pending,
                &mut x,
                &mut events,
                &mut directions,
                &mut segment_bases,
                &mut segment_minima,
            );
        }
        // A `\breathe` on the last beat is stored by the readers as a
        // Breath segment at the *next* measure's start tick (Morandi
        // measures 5 and 13). MuseScore moves it to the previous measure's
        // end (`rw/read400/read400.cpp:705-713`): it is right-aligned
        // against this measure's bar line.
        if let Some(next_measure) = score
            .measures
            .get(measure_index + 1)
            .filter(|next| next.start_tick == measure.end_tick())
        {
            if let Some(breath_segment) = next_measure.segments.iter().find(|segment| {
                segment.kind == SegmentType::Breath && segment.tick == measure.end_tick()
            }) {
                let seg = u16::try_from(segment_bases.len()).unwrap_or(u16::MAX);
                segment_bases.push(x);
                segment_minima.push(0);
                segment_stretch.push(0);
                segment_text_minima.push(0);
                for (track, item) in breath_segment
                    .iter_elements()
                    .filter(|(track, _)| track.staff().index() == staff_index)
                {
                    let SegmentItem::Breath(breath) = item else {
                        continue;
                    };
                    let glyph = breath_glyph(breath.kind);
                    let box_ = crate::right_aligned::RightAlignedBox::breath(
                        glyph,
                        glyph.starts_with("caesura"),
                        breath.placement == Placement::Below,
                        track.voice(),
                    );
                    let previous = crate::right_aligned::from_previous(
                        last_parts
                            .iter()
                            .map(|last| (last.0, last.1, last.2, last.3.as_slice())),
                        &box_,
                        style,
                    );
                    let direction_index = directions.len();
                    directions.push(DirectionAtom {
                        kind: DirectionKind::Breath { glyph },
                        x: previous.as_ref().map_or(x, |previous| previous.right),
                        segment: seg,
                        tick: (breath_segment.tick - measure.start_tick).ticks(1920) as i32,
                        placement: breath.placement,
                        measure: ordinal,
                        offset: None,
                        time: None,
                    });
                    pending_end_breath = Some(PendingEndRightAligned {
                        segment: seg,
                        target: RightTarget::Direction(direction_index),
                        box_,
                        previous,
                        barline_padding: crate::right_aligned::breath_barline_padding(),
                    });
                }
            }
        }
        if repeat_one_bar && !repeat_placed {
            // A mark on a measure without chord/rest segments still draws its
            // sign, as a synthetic full-measure rest (`measurelayout.cpp:1473-
            // 1514`).
            let measure_ticks = measure.len.ticks(1920) as i32;
            let seg_stretch =
                crate::spacing::duration_stretch(style.measure_spacing, measure_ticks, 480);
            let natural_width = QUARTER_NOTE_SPACE * seg_stretch
                / ((style.spacing_density * SP as f64) as i32).max(1);
            let seg = u16::try_from(segment_bases.len()).unwrap_or(u16::MAX);
            segment_bases.push(x);
            segment_minima.push(0);
            segment_stretch.push(seg_stretch);
            segment_text_minima.push(0);
            events.push(crate::measure_repeat::atom(
                measure,
                ordinal,
                staff_index,
                seg,
                x,
                measure_ticks,
            ));
            spring += seg_stretch;
            x += natural_width;
        }
        // The clef copied from the end of the MMRest's last underlying
        // measure is drawn at the MMRest end, before its closing bar line
        // (`measurelayout.cpp:277-301`).
        if let Some(new_clef) = mm_end_clef {
            // The trailing clef is a segment of its own at the MMRest end:
            // `getMeasureStartEndPos` (`measurelayout.cpp:1410-1413, 1433`)
            // stops the MMRest bar at its left edge, and the measure's bar
            // line stays after it.
            let base = x;
            segment_bases.push(base);
            segment_stretch.resize(segment_bases.len(), 0);
            let seg = u16::try_from(segment_bases.len() - 1).unwrap_or(u16::MAX);
            if new_clef != clef {
                let name = clef_name(new_clef);
                // `TLayout::layout(Clef*)` keeps the glyph at the segment x:
                // the H bar is already inset by `multiMeasureRestMargin`.
                events.push(Atom::at_segment(
                    base,
                    AtomKind::Clef {
                        name,
                        clef: new_clef,
                        small: true,
                    },
                    seg,
                ));
                x = base
                    + glyph_width(name) * SMALL_CLEF_MAG / 1024
                    + header_layout::after_clef_gap(NextElement::BarLine, &header_style);
                end_clef = Some(EndClef {
                    segment: seg,
                    show_courtesy: true,
                });
            }
            clef = new_clef;
            bottom = bottom_line_note(clef);
        }
        // LilyPond's `ChordNames` grid also attaches a label to header and
        // bar-line segments, not just to the last chord/rest. Its left-aligned
        // ink must clear the closing bar line by the same written distance as
        // two consecutive labels, and it must use the em the page draws.
        if let Some((label_x, width)) = measure_harmony {
            x = x.max(label_x + width + metrics.harmony_distance);
        }
        // Right-aligned items at the end of the measure
        // (`moveRightAlignedSegments`, `horizontalspacing.cpp:634-678`):
        // against the bar line a clef sits `clefBarlineDistance` sp and a
        // breath 1.0 sp to its left (`paddingtable.cpp:123, 176-180`), and
        // only their own staff's previous shapes push them
        // (`spaceAgainstPreviousSegments`, `:391-412`). The bar line takes
        // the extra room if that lower bound exceeds its natural position;
        // otherwise the measure keeps its width. A breath precedes an end
        // clef at the same tick (`dom/segment.h:41-77`).
        for pending in [pending_end_breath.take(), pending_end_clef.take()]
            .into_iter()
            .flatten()
        {
            let natural_barline = x;
            let (right_edge, barline_base) = crate::clef_spacing::end_clef_placement(
                pending.previous.map(|previous| previous.right),
                natural_barline,
                pending.barline_padding,
            );
            let delta = barline_base - natural_barline;
            if delta > 0 {
                for base in segment_bases.iter_mut().skip(usize::from(pending.segment)) {
                    *base += delta;
                }
                for event in &mut events {
                    if event.segment != u16::MAX && event.segment > pending.segment {
                        event.x += delta;
                    }
                }
                for direction in &mut directions {
                    if direction.measure == ordinal && direction.segment > pending.segment {
                        direction.x += delta;
                    }
                }
                x += delta;
            }
            if let Some(base) = segment_bases.get_mut(usize::from(pending.segment)) {
                *base = barline_base;
            }
            pending
                .target
                .place(right_edge, &pending.box_, &mut events, &mut directions);
            if let Some(previous) = pending.previous {
                let needed = (previous.right - previous.x) + pending.barline_padding;
                reserve_minimum(
                    &mut segment_minima,
                    &segment_bases,
                    x,
                    previous.segment,
                    pending.segment,
                    needed,
                );
            }
        }
        // At the end of a measure, a cue note on the last chord/rest faces
        // the next segment: a trailing clef/key/time signature when one is
        // drawn, or the end bar line (`HorizontalSpacing::minHorizontalDistance`,
        // `horizontalspacing.cpp:1216-1283`; `paddingtable.cpp`).
        if !last_cue_shapes.is_empty() {
            let pending = core::mem::take(&mut last_cue_shapes);
            for (cue_seg, cue_x, profile) in pending {
                let cue_base = segment_bases
                    .get(usize::from(cue_seg))
                    .copied()
                    .unwrap_or(cue_x);
                let cue_shift = cue_x - cue_base;
                let mut left_rel: Vec<crate::trill_cue_note::Shape> = profile;
                for shape in &mut left_rel {
                    shape.rect = shape.rect.moved(cue_shift, 0);
                }
                let mut target: Option<(u16, usize)> = None;
                for (index, event) in events.iter().enumerate() {
                    if event.segment == u16::MAX || event.segment <= cue_seg {
                        continue;
                    }
                    if !matches!(
                        event.kind,
                        AtomKind::Clef { .. } | AtomKind::KeySig { .. } | AtomKind::TimeSig { .. }
                    ) {
                        continue;
                    }
                    if target.is_none_or(|(segment, _)| event.segment < segment) {
                        target = Some((event.segment, index));
                    }
                }
                if let Some((target_seg, target_index)) = target {
                    let target_base = segment_bases
                        .get(usize::from(target_seg))
                        .copied()
                        .unwrap_or(x);
                    let sign = crate::trill_cue_note::sign_shape(
                        &events[target_index],
                        events[target_index].x - target_base,
                        style,
                    );
                    if let Some(needed) = crate::trill_cue_note::min_horizontal_distance(
                        &left_rel, &sign, false, style,
                    ) {
                        let have = target_base - cue_base;
                        let deficit = needed - have;
                        reserve_minimum(
                            &mut segment_minima,
                            &segment_bases,
                            x + text_extra,
                            cue_seg,
                            target_seg,
                            needed,
                        );
                        if deficit > 0 {
                            for base in segment_bases.iter_mut().skip(usize::from(target_seg)) {
                                *base += deficit;
                            }
                            for event in &mut events {
                                if event.segment != u16::MAX && event.segment >= target_seg {
                                    event.x += deficit;
                                }
                            }
                            for direction in &mut directions {
                                if direction.segment >= target_seg && direction.measure == ordinal {
                                    direction.x += deficit;
                                }
                            }
                            x += deficit;
                        }
                    }
                } else {
                    let bar_width = crate::barline_width::width(BarCode(1), &bar_style).max(1);
                    let barline = crate::trill_cue_note::barline_shape(bar_width);
                    if let Some(needed) = crate::trill_cue_note::min_horizontal_distance(
                        &left_rel, &barline, false, style,
                    ) {
                        let have = (x + text_extra) - cue_x;
                        let deficit = needed - have;
                        reserve_minimum(
                            &mut segment_minima,
                            &segment_bases,
                            x + text_extra,
                            cue_seg,
                            segment_bases.len() as u16,
                            needed,
                        );
                        if deficit > 0 {
                            x += deficit;
                        }
                    }
                }
            }
        }

        // An MMRest ends with the bar line of its last underlying measure
        // (`MeasureLayout::createMMRest`, `measurelayout.cpp:243-275`);
        // `position` was already advanced past the folded measures. It also
        // takes `repeatStart` and `repeatEnd` from the first or the last
        // measure (`measurelayout.cpp:303-304`), which `createEndBarLines`
        // turns into the end-repeat bar line (`:1699-1702`).
        let repeat_start =
            measure.start_bar_line.is_repeat_start() || last.start_bar_line.is_repeat_start();
        let repeat_end = measure.end_bar_line.is_repeat_end() || last.end_bar_line.is_repeat_end();
        let start_kind = measure.start_bar_line;
        let start_elem = bar_element(
            measure,
            staff_index,
            &[SegmentType::StartRepeatBarLine, SegmentType::BeginBarLine],
        );
        let mut start_bar = bar_code(start_kind);
        let begin_bar = bar_element(measure, staff_index, &[SegmentType::BeginBarLine])
            .map(|bar| bar_code(bar.kind))
            .unwrap_or(BarCode(0));
        let mut start_bar_span = crate::barline_types::span(start_kind, start_elem);
        let (mut end_bar, mut end_bar_span) = if mm_count > 1 || mm_rest_one {
            measure_end_bar(last, staff_index)
        } else if let Some((code, span)) = closing_bar {
            (code, span)
        } else {
            let kind = measure.end_bar_line;
            let bar = bar_element(measure, staff_index, &[SegmentType::EndBarLine]);
            (bar_code(kind), crate::barline_types::span(kind, bar))
        };
        if mm_count > 1 || mm_rest_one {
            if repeat_end && end_bar.0 != 5 && end_bar.0 != 6 {
                end_bar = BarCode(5);
                end_bar_span = crate::barline_types::BarSpan::FULL;
            }
            if repeat_start && !matches!(start_bar.0, 4 | 6) {
                start_bar = BarCode(4);
                start_bar_span = crate::barline_types::BarSpan::FULL;
            }
        }
        let min_measure_info = Some(crate::min_measure_width::info_for(
            measure,
            &first_cr_info,
            &events,
            &segment_bases,
            bracketed_accidental_padding,
            strokes,
        ));
        let mut atom = MeasureAtom {
            number: measure.number,
            numbering: numbering[measure_index],
            exclude_from_numbering: measure.exclude_from_numbering,
            measure_number_mode: measure.measure_number_mode,
            ordinal,
            width: x + text_extra,
            spring,
            events,
            start_bar,
            begin_bar,
            end_bar,
            start_bar_span,
            end_bar_span,
            bar_style,
            line_break,
            page_break,
            section_break,
            frame_before: 0,
            frame_header: false,
            frame_after: 0,
            frame_lead: 0,
            clef_name: clef_name(clef_at_start),
            clef: clef_at_start,
            start_key,
            start_repeat_chord_x: if start_bar.0 == 4 {
                start_repeat_chord_x
            } else {
                None
            },
            start_time,
            end_clef,
            trailer: None,
            hidden_clef: None,
            header_naturals: None,
            header_naturals_plan: KeyNaturals::NONE,
            key_fifths,
            mm_rest_count: mm_count.min(u16::MAX as usize) as u16,
            mm_rest_one,
            segment_bases,
            segment_minima,
            segment_stretch,
            segment_text_minima,
            timing,
            header_width: 0,
            min_measure: min_measure_info,
            repeat_marks: Vec::new(),
            directions,
            mid_bars,
            curves: Vec::new(),
            hairpins: Vec::new(),
            lines: Vec::new(),
            voltas: Vec::new(),
            text_lines: Vec::new(),
            glissandos: Vec::new(),
        };
        // // Port of `systemlayout.cpp:402-407`
        // (`MeasureLayout::createEndBarLines`): MuseScore generates a final
        // barline on the last measure even when the source has none. Its
        // two strokes are drawn to the left of the measure's right edge, so
        // the system's last fixed width is `endBarWidth + endBarDistance`
        // (styledef.cpp:147,149).
        // The last displayed atom may be a multi-measure rest whose ordinal
        // is the first underlying measure, so test the consumed source range
        // (`position` now counts all folded measures) rather than the
        // atom's number. An excerpt also ends at its last measure.
        let ends_range = position >= indices.len();
        if ends_range && atom.end_bar.0 == 1 {
            atom.end_bar = BarCode(3);
            atom.end_bar_span = crate::barline_types::BarSpan::FULL;
        }
        crate::frames::attach(
            score,
            &mut atom,
            measure_index,
            indices.get(position).copied(),
        );
        line_break |= atom.line_break;
        system_x += atom.width + crate::barline_width::width(atom.end_bar, &atom.bar_style);
        atoms.push(atom);
        // `HorizontalSpacing` works on one system at a time
        // (`horizontalspacing.cpp:47-89`); a lyric at the start of the next
        // system must not be pushed by the last syllable of this one.
        // `breaking::compute_with_atoms` ignores encoded breaks when the
        // caller asked for automatic layout. The spacing pass must do the
        // same: clearing the pair state here dropped the distance between the
        // last syllable of one encoded break and the first of the next, even
        // though both were engraved on the same system ("Tiensbon").
        if (line_break || section_break) && !ignore_encoded_breaks {
            system_x = 0;
            prev_lyrics.clear();
            last_text = [(0, 0); 3];
            last_harmony = None;
        }
    }
    crate::curves::attach(score, staff_index, &mut atoms, &note_places, syllabic_beams);
    crate::hairpins::attach(score, staff_index, &mut atoms);
    crate::lines::attach(score, staff_index, &mut atoms);
    crate::text_lines::attach(score, staff_index, &mut atoms);
    crate::glissandos::attach(score, staff_index, &mut atoms);
    mark_tuplet_extents(&mut atoms);
    atoms
}

/// Computes the atoms of every engraved staff and aligns their segment
/// positions. // Port of `HorizontalSpacing::computeMinWidth` and
/// `collectSegments` (`horizontalspacing.cpp:47-89, 262-327`): MuseScore
/// visits the segments of a system once, taking the largest minimum width
/// over all staves at each tick, then assigns that x to every staff. The
/// pivot model shares its segments between staves, so the segment index is
/// the alignment key.
/// Whether a staff has any note in the given measure range. A staff holding
/// only rests is the one Verovio's `condense: "auto"` hides (apart from the
/// first system when `condenseFirstPage` is false).
pub fn staff_has_notes(atoms: &[MeasureAtom], first: usize, count: usize) -> bool {
    atoms[first..(first + count).min(atoms.len())]
        .iter()
        .any(|measure| {
            measure.events.iter().any(|event| {
                matches!(event.kind, AtomKind::MeasureRepeat)
                    || event
                        .chord
                        .as_ref()
                        .is_some_and(|chord| !chord.notes.is_empty())
            })
        })
}

/// One system-level direction of an annotation, with its placement: tempo
/// and rehearsal marks carry `systemFlag` (`styledef.cpp:1155`).
fn system_direction(annotation: &Annotation) -> Option<(DirectionKind, Placement)> {
    match annotation {
        Annotation::Tempo(tempo) => {
            let text = tempo.text.plain();
            (!text.is_empty()).then(|| {
                (
                    DirectionKind::Tempo {
                        text: String::from(text),
                    },
                    tempo.placement,
                )
            })
        }
        Annotation::RehearsalMark(mark) => {
            let text = mark.text.plain();
            (!text.is_empty()).then(|| {
                (
                    DirectionKind::RehearsalMark {
                        text: String::from(text),
                        frame: mark.frame,
                    },
                    mark.placement,
                )
            })
        }
        _ => None,
    }
}

/// Port of `System::layoutSystem`: system objects (`systemFlag`,
/// `styledef.cpp:1155`) are engraved once on the system's top visible staff.
/// A staff hidden in that system (empty-staff hiding, not only a globally
/// hidden one) is never laid out, so copy its marks there, at that staff's
/// aligned segment x.
pub(crate) fn inject_system_directions(
    all: &mut [Vec<MeasureAtom>],
    score: &Score,
    staffs: &[crate::staffs::StaffInfo],
    systems: &[crate::breaking::SystemPlan],
) {
    for system in systems {
        let Some(&top) = system.visible_staves.first() else {
            continue;
        };
        let Some(top_index) = staffs.get(top).map(|staff| staff.index) else {
            continue;
        };
        let Some(atoms) = all.get_mut(top) else {
            continue;
        };
        let end = (system.first + system.count).min(atoms.len());
        for atom in &mut atoms[system.first..end] {
            let Some(measure) = score.measures.get(atom.ordinal) else {
                continue;
            };
            let boundaries = crate::timetick::measure_boundaries(score, measure);
            for (number, segment) in measure.segments.iter().enumerate() {
                let seg = number as u16;
                let x = atom.segment_bases.get(number).copied().unwrap_or(0);
                let time = (segment.kind == SegmentType::TimeTick)
                    .then(|| crate::timetick::anchor_at_tick(measure, &boundaries, segment.tick))
                    .flatten();
                let tick = (segment.tick - measure.start_tick).ticks(1920) as i32;
                for annotation in &segment.annotations {
                    let staff = annotation.track().staff();
                    // `visible_staves` holds positions in the engraver's staff
                    // list, not model staff indices.
                    let laid_out = staffs
                        .iter()
                        .position(|info| info.index == staff.index())
                        .is_some_and(|position| system.visible_staves.contains(&position));
                    if !annotation.annotation.visible() || staff.index() == top_index || laid_out {
                        continue;
                    }
                    if crate::measure_repeat::annotation_is_copied(
                        score,
                        atom.ordinal,
                        staff.index(),
                        segment.tick,
                        &annotation.annotation,
                    ) {
                        continue;
                    }
                    let Some((kind, placement)) = system_direction(&annotation.annotation) else {
                        continue;
                    };
                    if !atom
                        .directions
                        .iter()
                        .any(|direction| direction.segment == seg && direction.kind == kind)
                    {
                        atom.directions.push(DirectionAtom {
                            kind,
                            x,
                            segment: seg,
                            tick,
                            placement,
                            measure: atom.ordinal,
                            offset: None,
                            time,
                        });
                    }
                }
            }
        }
    }
}

pub fn compute(score: &Score) -> Vec<Vec<MeasureAtom>> {
    compute_with_options(score, &EngraveOptions::default())
}

/// Same pass with rendering options. Transposition and other option-driven
/// changes are applied to the compact atoms, never to the pivot model.
///
/// The text metrics come from the score's print style; an engraver whose
/// page geometry differs (a screen page, a zoom) calls
/// [`compute_with_metrics`] with [`TextMetrics::from_page`] instead.
pub fn compute_with_options(score: &Score, options: &EngraveOptions) -> Vec<Vec<MeasureAtom>> {
    let mut metrics = TextMetrics::from_style(&score.engraving.style, options.text_scale);
    // The print-style path does not carry a PageSpec; the caller's text size
    // still scales written distances as it scales the font.
    let size = options.lyric_size_mei.unwrap_or(options.lyric_size);
    metrics.harmony_distance = scaled_harmony_distance(size);
    metrics.text_size_scale = size / crate::options::VEROVIO_LYRIC_SIZE;
    compute_with_metrics(score, options, metrics)
}

/// Fifths of the first key signature of the piece: the reference key the
/// transposition spelling is chosen from.
fn first_key_fifths(score: &Score) -> i8 {
    for measure in &score.measures {
        for segment in &measure.segments {
            if segment.kind != SegmentType::KeySig {
                continue;
            }
            for (_, item) in segment.iter_elements() {
                if let SegmentItem::KeySig(key) = item {
                    return written_fifths(key);
                }
            }
        }
    }
    0
}

/// The enharmonic spelling of a `semitones` transposition that gives the
/// simplest key signature from `start_fifths`.
///
/// The key moves by `7 * chromatic - 12 * diatonic` fifths, exactly like a
/// note through `transpose_tpc` (`transpose.cpp:718-741`): each diatonic step
/// is another enharmonic spelling of the same sounding interval. Keep the
/// spelling whose key has the fewest accidentals (`|fifths|`), and on the
/// 6/-6 tie prefer flats, as MuseScore's `transposeKey` does.
fn transposition_interval(start_fifths: i8, semitones: i32) -> Transpose {
    let target = i32::from(start_fifths) + 7 * semitones;
    let mut fifths = target.rem_euclid(12);
    if fifths > 6 {
        fifths -= 12;
    } else if fifths == 6 {
        // +6 and -6 are equally simple: MuseScore prefers flats.
        fifths = -6;
    }
    let diatonic = (target - fifths) / 12;
    Transpose::new(diatonic, semitones)
}

/// Atom pass with the exact text ems the page pass will draw.
///
/// Each staff reserves the lyric widths of its own magnitude: a part reduced
/// by `part_mag_percent` draws its syllables smaller (`TextFragment::font`,
/// `dom/textbase.cpp:859-925`), so measuring them at the page em would keep
/// the whole system wider than MuseScore does.
pub fn compute_with_metrics(
    score: &Score,
    options: &EngraveOptions,
    metrics: TextMetrics,
) -> Vec<Vec<MeasureAtom>> {
    let semitones = options.transpose_semitones;
    // The spelling of the transposition is chosen once, from the piece's
    // first key signature: the notes and every key signature then move by
    // the same interval, so the whole piece stays coherent.
    let extra =
        (semitones != 0).then(|| transposition_interval(first_key_fifths(score), semitones));
    let staffs = crate::staffs::StaffInfo::from_score_with_options(score, options);
    let first_visible: Vec<usize> = (0..staffs.len()).collect();
    let first_begin_bar = crate::decor::initial_barline_drawn(&staffs, &first_visible);
    let mut all: Vec<Vec<MeasureAtom>> = staffs
        .iter()
        .map(|staff| {
            compute_staff(
                score,
                staff.index,
                extra,
                metrics.with_lyric_mag(staff.mag),
                options.measure_range,
                options.ignore_encoded_breaks,
                options.syllabic_beams,
                first_begin_bar,
            )
        })
        .collect();
    // Voltas are system decorations, attached to the top visible staff like
    // repeat marks (`SystemLayout::layoutVoltas`).
    if let Some(top) = all.first_mut() {
        crate::volta::attach(score, top);
    }
    // Repeat marks are system decorations: MuseScore engraves them once, on
    // the staff of `Marker::staffIdx()`; the plan draws them above the top
    // visible staff, so only that staff's atoms keep the marks.
    if let Some(top) = all.first_mut() {
        for atom in top.iter_mut() {
            if let Some(measure) = score.measures.get(atom.ordinal) {
                // The LilyPond reader appends one `RepeatMark` per voice that
                // carries the `\repeat segno`, so the same textual mark is
                // present several times in one measure (four voices on the
                // Morandi score). They are one visual decoration: keep the
                // first occurrence of each (class, glyph/text, placement).
                let mut marks: Vec<RepeatMarkAtom> = Vec::new();
                for mark in &measure.repeat_marks {
                    let tick = match mark {
                        RepeatMark::Marker(value) => value.tick,
                        RepeatMark::Jump(_) => None,
                    };
                    let Some(mut drawn) = RepeatMarkAtom::from_model(mark) else {
                        continue;
                    };
                    if drawn.is_empty() {
                        continue;
                    }
                    // A `\repeat segno` whose body starts mid-measure carries
                    // the tick of that first note; anchor the glyph on its
                    // segment rather than on the measure's opening bar line
                    // (`lily/repeat-styler.cc:131-137`).
                    if let Some(tick) = tick {
                        let segment = measure
                            .segments
                            .iter()
                            .position(|segment| {
                                segment.tick == tick && segment.kind == SegmentType::ChordRest
                            })
                            .or_else(|| {
                                measure
                                    .segments
                                    .iter()
                                    .position(|segment| segment.tick == tick)
                            });
                        drawn.segment = segment.and_then(|index| u16::try_from(index).ok());
                    }
                    if !marks.contains(&drawn) {
                        marks.push(drawn);
                    }
                }
                atom.repeat_marks = marks;
            }
        }
    }
    // `TempoText` carries `tempoSystemFlag` true (`styledef.cpp:1155`), so it
    // is a system text: MuseScore engraves one instance above the top staff,
    // not one per staff carrying the same global tempo. The LilyPond reader
    // attaches `\tempo` from the global block to every staff, so keep the
    // tempo of the first visible staff only.
    for atoms in all.iter_mut().skip(1) {
        for atom in atoms.iter_mut() {
            atom.directions
                .retain(|direction| !matches!(direction.kind, DirectionKind::Tempo { .. }));
        }
    }
    crate::cross_staff::resolve(score, &staffs, &mut all);
    let mut all = align_staves(all);
    crate::cross_beam_spacing::apply(
        score,
        &staffs,
        &score.engraving.style,
        &mut all,
        options.syllabic_beams,
    );
    crate::courtesy::prepare(&mut all, &score.engraving.style);
    all
}

/// Aligns every source segment to one x per tick across the staves of a
/// system. // Port of `HorizontalSpacing::computeMinWidth` / `collectSegments`
/// (`horizontalspacing.cpp:47-89`, `:262-327`): the minimum width of a segment
/// is the largest demand of the staves at that tick, and positions accumulate
/// from one segment to the next.
fn align_staves(mut all: Vec<Vec<MeasureAtom>>) -> Vec<Vec<MeasureAtom>> {
    if all.len() < 2 {
        return all;
    }
    for measure in 0..all[0].len() {
        let tails: Vec<i32> = all
            .iter()
            .map(|atoms| {
                let atom = &atoms[measure];
                atom.width - atom.segment_bases.last().copied().unwrap_or(atom.width)
            })
            .collect();
        // A shared segment x adopts the widest staff's shape demand: the
        // lyric shortfall is already in that staff's bases, so the maximum
        // here keeps one width per tick.
        let count = all
            .iter()
            .map(|atoms| atoms[measure].segment_bases.len())
            .max()
            .unwrap_or(0);
        // Each staff's segment spans *before* alignment: a lyric shape demand
        // is already included in the span that ends at the segment it pushes
        // (`horizontalspacing.cpp:1216-1266`, `:1583-1601`).
        // Taking the widest absolute x at every segment loses that demand when
        // the same staff's previous segment sat further left than another
        // staff's (measured on the private score: the "Ré"/"dem" span fell
        // from 5.68 sp to 3.48 sp and the syllables overlapped).
        let natural: alloc::vec::Vec<alloc::vec::Vec<i32>> = all
            .iter()
            .map(|atoms| atoms[measure].segment_bases.clone())
            .collect();
        let mut previous_common = 0i32;
        for segment in 0..count {
            let mut common = all
                .iter()
                .filter_map(|atoms| atoms[measure].segment_bases.get(segment))
                .copied()
                .max()
                .unwrap_or(0);
            if segment > 0 {
                // `spaceAgainstPreviousSegments` accumulates the largest span
                // of the segments at the same tick (`:343-417`), so a fixed
                // lyric width must survive the cross-stave alignment too.
                for natural_staff in natural.iter().take(all.len()) {
                    let (Some(now), Some(before)) = (
                        natural_staff.get(segment).copied(),
                        natural_staff.get(segment - 1).copied(),
                    ) else {
                        continue;
                    };
                    // Preserve each staff's original span across the
                    // cross-staff alignment: a segment that is pushed right
                    // by an earlier alignment (or by another staff's wider
                    // shape) must carry the following segments with it, so
                    // the distance between a note and the bar line (or between
                    // two chords) is not silently shrunk. Previously this
                    // was done only for segments carrying a lyric offset; doing
                    // it for every segment fixes the note-bar gap on multi-staff
                    // systems (Morandi: noteBarDistance).
                    common = common.max(previous_common + (now - before).max(0));
                }
            }
            for atoms in &mut all {
                let Some(base) = atoms[measure].segment_bases.get_mut(segment) else {
                    continue;
                };
                let delta = common - *base;
                *base = common;
                if delta != 0 {
                    for event in &mut atoms[measure].events {
                        if usize::from(event.segment) == segment {
                            event.x += delta;
                        }
                    }
                }
            }
            previous_common = common;
        }
        // The measure ends where the last (possibly shifted) segment ends.
        for (staff, atoms) in all.iter_mut().enumerate() {
            let atom = &mut atoms[measure];
            let last_base = atom.segment_bases.last().copied().unwrap_or(0);
            atom.width = last_base + tails[staff].max(0);
        }
        // Same grid for every staff: the keyless start-repeat chord position
        // is the widest staff's, as the aligned segment bases above.
        if let Some(common) = all
            .iter()
            .filter_map(|atoms| atoms[measure].start_repeat_chord_x)
            .max()
        {
            for atoms in &mut all {
                atoms[measure].start_repeat_chord_x = Some(common);
            }
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use scoretk_core::model::tpc;

    #[test]
    fn a_down_stem_hook_does_not_widen_the_segment() {
        // `ChordLayout::fillShape` adds the hook at the stem tip
        // (`chordlayout.cpp:3355-3480`): right of the head for an up stem,
        // left of it for a down stem. `HorizontalSpacing::spaceSegments`
        // (`horizontalspacing.cpp:262-327`) only advances by the segment's
        // natural width, so a down hook cannot push the next segment; the
        // old max(flag up, flag down) reserve did, one flag width too far.
        use scoretk_core::model::{
            Chord, ChordRest, Duration, Measure, Note, Part, Segment, SegmentItem, SegmentType,
            Staff, StemDirection, Track,
        };
        let gap = |direction: Option<StemDirection>| {
            let mut score = Score::new();
            let part = score.add_part(Part::new("S", "S"));
            let staff = score.add_staff_with(part, Staff::new(part));
            let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
            let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
            let item = match direction {
                Some(direction) => {
                    let note = score.add_note(Note::new(60, 14));
                    let mut chord = Chord::default();
                    chord.notes.push(note);
                    chord.engraving.stem = direction;
                    let mut cr = ChordRest::chord(Duration::eighth());
                    cr.kind = scoretk_core::model::ChordRestKind::Chord(chord);
                    SegmentItem::ChordRest(cr)
                }
                None => SegmentItem::ChordRest(ChordRest::rest(Duration::eighth())),
            };
            segment.set_element(Track::new(staff, 0), item);
            measure.add_segment(segment);
            let mut segment = Segment::new(SegmentType::ChordRest, Fraction::new(1, 8), 1);
            segment.set_element(
                Track::new(staff, 0),
                SegmentItem::ChordRest(ChordRest::rest(Duration::eighth())),
            );
            measure.add_segment(segment);
            score.add_measure(measure);
            let metrics = TextMetrics::from_style(&score.engraving.style, 1.0);
            let atoms = compute_staff(&score, 0, None, metrics, None, false, true, false);
            atoms[0].segment_bases[1] - atoms[0].segment_bases[0]
        };
        let rest = gap(None);
        let down = gap(Some(StemDirection::Down));
        let up = gap(Some(StemDirection::Up));
        assert_eq!(down, rest, "a down hook lies left of the head");
        assert!(
            up > rest,
            "an up hook extends the right shape: {up} > {rest}"
        );
    }

    #[test]
    fn note_note_minimum_follows_shape_intersection() {
        // // Port of `computeNotePadding` (`horizontalspacing.cpp:1472-1487`):
        // `minNoteDistance` only pads two notes of the same voice (or exactly
        // adjacent in time) whose shapes intersect; otherwise the padding
        // table's note-note value (0.1 sp) applies (`paddingtable.cpp:55`).
        use scoretk_core::model::{
            Chord, ChordRest, Duration, DurationType, Measure, Note, Part, Segment, SegmentItem,
            SegmentType, Staff, Track,
        };
        let span = |second_pitch: u8| {
            let mut score = Score::new();
            let part = score.add_part(Part::new("S", "S"));
            let staff = score.add_staff_with(part, Staff::new(part));
            let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
            for (index, pitch) in [60, second_pitch].into_iter().enumerate() {
                let note = score.add_note(Note::new(pitch, 14));
                let mut chord = Chord::default();
                chord.notes.push(note);
                let mut cr = ChordRest::chord(Duration::new(DurationType::ThirtySecond));
                cr.kind = scoretk_core::model::ChordRestKind::Chord(chord);
                let mut segment =
                    Segment::new(SegmentType::ChordRest, Fraction::new(index as i64, 32), 1);
                segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(cr));
                measure.add_segment(segment);
            }
            score.add_measure(measure);
            let metrics = TextMetrics::from_style(&score.engraving.style, 1.0);
            let atoms = compute_staff(&score, 0, None, metrics, None, false, true, false);
            atoms[0].segment_bases[1] - atoms[0].segment_bases[0]
        };
        let head = glyph_width("noteheadBlack");
        let min = (scoretk_core::model::StyleSettings::for_version(4).min_note_distance_sp
            * SP as f64) as i32;
        assert_eq!(
            span(72),
            head + SP / 10,
            "an octave apart: the shapes do not intersect, the table padding applies"
        );
        assert_eq!(
            span(60),
            head + min,
            "same pitch: the shapes intersect, minNoteDistance applies"
        );
    }

    #[test]
    fn a_shape_constrains_only_the_next_segment_of_its_own_staff() {
        // // Port of `spaceAgainstPreviousSegments` (`horizontalspacing.cpp:
        // 343-417`) and `minHorizontalDistance(Segment*, Segment*)`
        // (`:1294-1330`): the minimum is taken staff by staff, and a staff
        // with a shape in only one of two segments states nothing. Two voices
        // alternating (each note in its own segment, never together) keep
        // their plain springs.
        use scoretk_core::model::{
            Chord, ChordRest, Duration, DurationType, Measure, Note, Part, Segment, SegmentItem,
            SegmentType, Staff, Track,
        };
        let mut score = Score::new();
        let first_part = score.add_part(Part::new("A", "A"));
        let first = score.add_staff_with(first_part, Staff::new(first_part));
        let second_part = score.add_part(Part::new("B", "B"));
        let second = score.add_staff_with(second_part, Staff::new(second_part));
        let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
        for (index, staff) in [first, second].into_iter().enumerate() {
            let note = score.add_note(Note::new(67, 14));
            let mut chord = Chord::default();
            chord.notes.push(note);
            let mut cr = ChordRest::chord(Duration::new(DurationType::ThirtySecond));
            cr.kind = scoretk_core::model::ChordRestKind::Chord(chord);
            let mut segment =
                Segment::new(SegmentType::ChordRest, Fraction::new(index as i64, 32), 1);
            segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(cr));
            measure.add_segment(segment);
        }
        score.add_measure(measure);
        let metrics = TextMetrics::from_style(&score.engraving.style, 1.0);
        let atoms = compute_staff(
            &score,
            first.index(),
            None,
            metrics,
            None,
            false,
            true,
            false,
        );
        let stretch =
            crate::spacing::duration_stretch(score.engraving.style.measure_spacing, 60, 480);
        assert_eq!(
            atoms[0].segment_bases[1] - atoms[0].segment_bases[0],
            QUARTER_NOTE_SPACE * stretch / 1024,
            "a note on another staff must not reserve a head between the two segments"
        );
    }

    #[test]
    fn bar_line_distances_are_the_style_values() {
        // // Port of `horizontalspacing.cpp:1195` (bar line → first chord is
        // `barNoteDistance`) and `paddingtable.cpp` (NOTE→BAR_LINE is
        // `noteBarDistance`). The 0.1 sp absolute minimum is a floor applied
        // to each shape distance (`:1219`, `:1244`), never added on top.
        use scoretk_core::model::{
            ChordRest, Duration, DurationType, Measure, Part, Segment, SegmentItem, SegmentType,
            Staff, Track,
        };
        let mut score = Score::new();
        let part = score.add_part(Part::new("S", "S"));
        let staff = score.add_staff_with(part, Staff::new(part));
        for measure_index in 0..2 {
            let mut measure = Measure::new(measure_index, Fraction::ZERO, Fraction::new(1, 1));
            if measure_index == 0 {
                let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
                segment.set_element(
                    Track::new(staff, 0),
                    SegmentItem::ChordRest(ChordRest::rest(Duration::quarter())),
                );
                measure.add_segment(segment);
            } else {
                for index in 0..8 {
                    let mut segment =
                        Segment::new(SegmentType::ChordRest, Fraction::new(index, 8), 1);
                    segment.set_element(
                        Track::new(staff, 0),
                        SegmentItem::ChordRest(ChordRest::rest(Duration::eighth())),
                    );
                    measure.add_segment(segment);
                }
                // A 16th rest at the end of the measure: its ink, not its
                // duration stretch, meets the bar line.
                let mut segment = Segment::new(SegmentType::ChordRest, Fraction::new(15, 16), 1);
                segment.set_element(
                    Track::new(staff, 0),
                    SegmentItem::ChordRest(ChordRest::rest(Duration::new(DurationType::Sixteenth))),
                );
                measure.add_segment(segment);
            }
            score.add_measure(measure);
        }
        let style = &score.engraving.style;
        let metrics = TextMetrics::from_style(style, 1.0);
        let atoms = compute_staff(&score, 0, None, metrics, None, false, true, false);
        assert_eq!(
            atoms[1].segment_bases[0],
            (style.bar_note_distance_sp * SP as f64) as i32,
            "bar line → first chord is barNoteDistance, without an extra 0.1 sp"
        );
        let last = atoms[1].width - atoms[1].segment_bases.last().copied().unwrap();
        assert_eq!(
            last,
            glyph_width("noteheadBlack") + (style.note_bar_distance_sp * SP as f64) as i32,
            "NOTE→BAR_LINE is noteBarDistance from the ink edge"
        );
    }

    #[test]
    fn lyric_shapes_use_the_page_spec_font_size() {
        use scoretk_core::model::{
            Chord, ChordRest, Clef, ClefType, Duration, Lyrics, Measure, Note, Part, Segment,
            SegmentItem, SegmentType, Staff, Track,
        };
        let mut score = Score::new();
        let part = score.add_part(Part::new("Voice", "V."));
        score.add_staff_with(part, Staff::new(part));
        let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
        let mut seg = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
        seg.set_element(
            Track::from_raw(0),
            SegmentItem::Clef(Clef::new(ClefType::G)),
        );
        measure.add_segment(seg);
        for (index, text) in ["est", "char-mant"].into_iter().enumerate() {
            let note = score.add_note(Note::new(67, 14));
            let mut cr = ChordRest::chord(Duration::half());
            cr.lyrics.push(Lyrics::new(0, LyricsSyllabic::Single, text));
            cr.kind = scoretk_core::model::ChordRestKind::Chord(Chord {
                notes: alloc::vec![note],
                ..Default::default()
            });
            let mut seg = Segment::new(SegmentType::ChordRest, Fraction::new(index as i64, 2), 1);
            seg.set_element(Track::from_raw(0), SegmentItem::ChordRest(cr));
            measure.add_segment(seg);
        }
        score.add_measure(measure);
        // `Engraver::build` measures with the page spec, not with the
        // score's print style: reproduce that path for both settings.
        let metrics = |options: &EngraveOptions| {
            let spec = crate::layout::PageSpec::from_score_with_options(&score, options);
            compute_with_metrics(&score, options, TextMetrics::from_page(&spec))
        };
        let default = metrics(&EngraveOptions::default());
        let big_options = EngraveOptions {
            lyric_size: 7.0,
            ..EngraveOptions::default()
        };
        let big = metrics(&big_options);
        // Segment 0 is the clef header, 1 and 2 the two lyric-bearing notes.
        let plain_gap = default[0][0].segment_bases[2] - default[0][0].segment_bases[1];
        let big_gap = big[0][0].segment_bases[2] - big[0][0].segment_bases[1];
        // The drawn glyphs are 7/4.5 times larger: the reserved demand must grow
        // with them, not with the style's fixed 10 pt em as before.
        let spec = crate::layout::PageSpec::from_score_with_options(&score, &big_options);
        let em = crate::layout::lyric_em(&spec);
        let (l1, r1) = crate::layout::text_ink_bounds("est", em, false, false);
        let (l2, r2) = crate::layout::text_ink_bounds("char-mant", em, false, false);
        let needed = lyric_pair_distance(
            LyricsSyllabic::Single,
            r1 - l1,
            r2 - l2,
            &score.engraving.style,
            1.0,
            em,
        );
        assert!(needed > 0);
        assert!(
            big_gap >= needed,
            "segment gap {big_gap} must reserve the lyric pair distance {needed}"
        );
        assert!(
            big_gap > plain_gap,
            "bigger lyrics must widen the gap ({big_gap} <= {plain_gap})"
        );
    }

    #[test]
    fn text_metrics_agree_on_the_em_of_every_text_family() {
        // The spacing pass and the page pass must reserve the same ems: at
        // the witness 1.25 mm spatium, 11 pt lyrics are 2270 and 12 pt
        // harmony 2477 (measured against the 1.75 mm default), not
        // the 3178/3467 of the score's own spatium. The tempo text follows
        // the lyric size.
        use scoretk_core::model::StyleSettings;

        let style = StyleSettings {
            spatium_mm: 1.25,
            lyrics_font_size: 11.0,
            ..StyleSettings::for_version(4)
        };
        let spec = PageSpec {
            spatium_mm: style.spatium_mm,
            lyric_font_size: style.lyrics_font_size,
            lyric_font_spatium_dependent: style.lyrics_font_spatium_dependent,
            ..PageSpec::default()
        };
        let from_style = TextMetrics::from_style(&style, 1.0);
        let from_page = TextMetrics::from_page(&spec);
        assert_eq!(from_style.lyric_em, 2270);
        assert_eq!(from_style.harmony_em, 2477);
        assert_eq!(from_style.tempo_em, 2270);
        assert_eq!(from_style, from_page);
    }

    #[test]
    fn melisma_end_is_the_last_spanned_segment_on_the_track() {
        use scoretk_core::model::{
            Chord, ChordRest, Duration, Measure, Note, Part, Segment, SegmentItem, SegmentType,
            Staff, Track,
        };
        let mut score = Score::new();
        let part = score.add_part(Part::new("Voice", "V."));
        score.add_staff_with(part, Staff::new(part));
        let track = Track::from_raw(0);
        let measures: [(usize, Fraction, &[Fraction]); 2] = [
            (
                0,
                Fraction::ZERO,
                &[Fraction::ZERO, Fraction::new(1, 4), Fraction::new(1, 2)],
            ),
            (1, Fraction::new(1, 1), &[Fraction::new(1, 1)]),
        ];
        for (number, start, ticks) in measures {
            let mut measure = Measure::new(number, start, Fraction::new(1, 1));
            for tick in ticks {
                let note = score.add_note(Note::new(67, 14));
                let mut cr = ChordRest::chord(Duration::quarter());
                cr.kind = scoretk_core::model::ChordRestKind::Chord(Chord {
                    notes: alloc::vec![note],
                    ..Default::default()
                });
                let mut seg = Segment::new(SegmentType::ChordRest, *tick, 1);
                seg.set_element(track, SegmentItem::ChordRest(cr));
                measure.add_segment(seg);
            }
            score.add_measure(measure);
        }
        // `_ticks` points at the beginning of the last spanned segment, and
        // that segment is included (`lyricslayout.cpp:471-478`).
        assert_eq!(
            melisma_end(&score, track, 0, 0, Fraction::new(1, 2)),
            Some(MelismaEnd::Segment(0, 2))
        );
        assert_eq!(
            melisma_end(&score, track, 0, 0, Fraction::new(1, 4)),
            Some(MelismaEnd::Segment(0, 1))
        );
        // Across the bar line: tick 1 is the first chord of measure 1.
        assert_eq!(
            melisma_end(&score, track, 0, 0, Fraction::new(1, 1)),
            Some(MelismaEnd::Segment(1, 0))
        );
        // `TEMP_MELISMA_TICKS` (1/1920) spans its own chord only.
        assert_eq!(
            melisma_end(&score, track, 0, 0, Fraction::new(1, 1920)),
            Some(MelismaEnd::Temp(0, 0))
        );
    }

    #[test]
    fn same_verse_lyrics_reserve_the_shape_and_dash_padding() {
        // Two 2 sp syllables need their two half-shapes plus the table
        // padding. A word boundary keeps a real space; `Begin`/`Middle`
        // reserve the dash room: minimum dash + 2 * visible margins (~em/4).
        let style = StyleSettings::for_version(4);
        let em = 2 * SP;
        assert_eq!(
            lyric_pair_distance(LyricsSyllabic::Single, 2 * SP, 2 * SP, &style, 1.0, em),
            2 * SP + LYRIC_WORD_SPACE
        );
        assert_eq!(
            lyric_pair_distance(LyricsSyllabic::End, 2 * SP, 2 * SP, &style, 1.0, em),
            2 * SP + LYRIC_WORD_SPACE
        );
        assert_eq!(
            lyric_pair_distance(LyricsSyllabic::Begin, 2 * SP, 2 * SP, &style, 1.0, em),
            2 * SP + (style.lyrics_dash_min_length_sp * SP as f64) as i32 + 2 * (em / 4)
        );
        // A score's `lyricsMinDistance` raises the floor.
        let mut style = style;
        style.lyrics_min_distance_sp = 1.0;
        assert_eq!(
            lyric_pair_distance(LyricsSyllabic::Single, 2 * SP, 2 * SP, &style, 1.0, em),
            3 * SP
        );
        style.lyrics_min_distance_sp = 0.0;
        assert_eq!(
            lyric_pair_distance(LyricsSyllabic::Single, 2 * SP, 2 * SP, &style, 1.0, em),
            2 * SP + LYRIC_WORD_SPACE
        );
    }

    #[test]
    fn lyric_dash_margin_scales_with_text_size() {
        // Visible margin around a hyphen is proportional to the lyric em.
        let style = StyleSettings::for_version(4);
        let small = lyric_pair_distance(LyricsSyllabic::Begin, 2 * SP, 2 * SP, &style, 1.0, 2 * SP);
        let big = lyric_pair_distance(LyricsSyllabic::Begin, 2 * SP, 2 * SP, &style, 1.0, 4 * SP);
        assert!(
            big - small == 2 * (4 * SP / 4 - 2 * SP / 4),
            "margin must scale with em"
        );
    }

    /// One quarter chord carrying a single lyric syllable.
    fn lyric_chord_segment(
        score: &mut Score,
        staff: scoretk_core::model::StaffId,
        tick: Fraction,
        text: &str,
    ) -> scoretk_core::model::Segment {
        use scoretk_core::model::{
            Chord, ChordRest, Duration, Lyrics, Note, Segment, SegmentItem, SegmentType, Track,
        };
        let note = score.add_note(Note::new(67, 14));
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut rest = ChordRest::chord(Duration::quarter());
        rest.kind = scoretk_core::model::ChordRestKind::Chord(chord);
        rest.lyrics
            .push(Lyrics::new(0, LyricsSyllabic::Single, text));
        let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
        segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(rest));
        segment
    }

    #[test]
    fn a_lyric_pair_keeps_a_full_space_as_its_incompressible_minimum() {
        // A squeezed system may only eat the duration spring: two syllables
        // keep their ink plus one full staff space, not merely the 0.6 sp
        // natural word gap (`LYRIC_WORD_SPACE`). Measured on the private
        // score: at the 0.6 sp floor "like" and "stars" touched, while the
        // unsqueezed (stretched) system kept a full space.
        use scoretk_core::model::{Measure, Part, Staff};
        let mut score = Score::new();
        let part = score.add_part(Part::new("S", "S"));
        let staff = score.add_staff_with(part, Staff::new(part));
        let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
        measure.add_segment(lyric_chord_segment(
            &mut score,
            staff,
            Fraction::ZERO,
            "Gloria",
        ));
        measure.add_segment(lyric_chord_segment(
            &mut score,
            staff,
            Fraction::QUARTER,
            "amen",
        ));
        score.add_measure(measure);
        let metrics = TextMetrics::from_style(&score.engraving.style, 1.0);
        let atoms = compute_staff(&score, 0, None, metrics, None, false, true, false);
        let em = metrics.lyric_em;
        let (l1, r1) = crate::layout::text_ink_bounds("Gloria", em, false, false);
        let (l2, r2) = crate::layout::text_ink_bounds("amen", em, false, false);
        let natural = lyric_pair_distance(
            LyricsSyllabic::Single,
            r1 - l1,
            r2 - l2,
            &score.engraving.style,
            1.0,
            em,
        );
        let one_space = (r1 - l1 + r2 - l2) / 2 + SP;
        assert!(
            natural < one_space,
            "the natural word gap is the tight one: {natural} vs {one_space}"
        );
        let minimum = atoms[0].segment_minima.iter().copied().max().unwrap_or(0);
        assert!(
            minimum >= one_space,
            "squeeze minimum {minimum} must keep a full space ({one_space})"
        );
    }

    #[test]
    fn a_lyric_pair_across_a_barline_keeps_a_full_space_as_its_minimum() {
        // The pair does not stop at a measure boundary: the first measure's
        // trailing span carries it, and that span must keep a full space too
        // (not the 0.6 sp word gap).
        use scoretk_core::model::{Measure, Part, Staff};
        let mut score = Score::new();
        let part = score.add_part(Part::new("S", "S"));
        let staff = score.add_staff_with(part, Staff::new(part));
        let mut first = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
        first.add_segment(lyric_chord_segment(
            &mut score,
            staff,
            Fraction::ZERO,
            "Gloria",
        ));
        score.add_measure(first);
        let mut second = Measure::new(1, Fraction::new(1, 1), Fraction::new(1, 1));
        second.add_segment(lyric_chord_segment(
            &mut score,
            staff,
            Fraction::new(1, 1),
            "amen",
        ));
        score.add_measure(second);
        let metrics = TextMetrics::from_style(&score.engraving.style, 1.0);
        let atoms = compute_staff(&score, 0, None, metrics, None, false, true, false);
        let em = metrics.lyric_em;
        let (l1, r1) = crate::layout::text_ink_bounds("Gloria", em, false, false);
        let (l2, r2) = crate::layout::text_ink_bounds("amen", em, false, false);
        let one_space = (r1 - l1 + r2 - l2) / 2 + SP;
        let minimum = atoms[0].segment_minima.last().copied().unwrap_or(0);
        assert!(
            minimum >= one_space,
            "the trailing span carries the pair: {minimum} >= {one_space}"
        );
    }

    #[test]
    fn lyric_demand_widens_the_segment_not_the_bar_line() {
        // `HorizontalSpacing::minHorizontalDistance` (`horizontalspacing.cpp:
        // 1216-1266`) puts the syllable shapes' minimum distance in the
        // *segment* width. A demand added to the measure's end would still
        // draw the two syllables on top of each other.
        use alloc::vec;
        use scoretk_core::model::{
            Chord, ChordRest, Duration, Lyrics, Measure, Note, Part, Segment, SegmentItem,
            SegmentType, Staff, Track,
        };
        let score_with = |with_lyrics: bool| {
            let mut score = Score::new();
            let part = score.add_part(Part::new("S", "S"));
            let staff = score.add_staff_with(part, Staff::new(part));
            let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
            for (index, tick) in [Fraction::ZERO, Fraction::QUARTER].into_iter().enumerate() {
                let note = score.add_note(Note::new(67, 14));
                let mut chord = Chord::default();
                chord.notes.push(note);
                let mut rest = ChordRest::chord(Duration::quarter());
                rest.kind = scoretk_core::model::ChordRestKind::Chord(chord);
                if with_lyrics {
                    let text = if index == 0 { "Mi" } else { "nuit" };
                    rest.lyrics = vec![Lyrics::new(
                        0,
                        if index == 0 {
                            LyricsSyllabic::Begin
                        } else {
                            LyricsSyllabic::End
                        },
                        text,
                    )];
                }
                let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
                segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(rest));
                measure.add_segment(segment);
            }
            score.add_measure(measure);
            score
        };
        let metrics = TextMetrics::from_style(&score_with(true).engraving.style, 1.0);
        let plain = compute_staff(
            &score_with(false),
            0,
            None,
            metrics,
            None,
            false,
            true,
            false,
        );
        let with_lyrics = compute_staff(
            &score_with(true),
            0,
            None,
            metrics,
            None,
            false,
            true,
            false,
        );
        let plain_gap = plain[0].segment_bases[1] - plain[0].segment_bases[0];
        let lyric_gap = with_lyrics[0].segment_bases[1] - with_lyrics[0].segment_bases[0];
        let style = &score_with(true).engraving.style;
        let em = metrics.lyric_em;
        let (l1, r1) = crate::layout::text_ink_bounds("Mi", em, false, false);
        let (l2, r2) = crate::layout::text_ink_bounds("nuit", em, false, false);
        let needed = lyric_pair_distance(LyricsSyllabic::Begin, r1 - l1, r2 - l2, style, 1.0, em);
        assert!(
            lyric_gap >= needed,
            "segment gap {lyric_gap} must reserve the lyric pair distance {needed}"
        );
        assert!(lyric_gap > plain_gap);
        assert!(with_lyrics[0].width >= plain[0].width);
    }

    #[test]
    fn a_reduced_part_reserves_its_lyrics_at_its_own_size() {
        // A lyric syllable is drawn with `style size * staffMag`
        // (`TextFragment::font`, `dom/textbase.cpp:859-925`), so a reduced
        // part must not reserve the full-size syllable on the shared segment
        // grid either. `compute_with_metrics` reads the magnitude of every
        // staff through `EngraveOptions`/`Staff::user_mag_percent`.
        use scoretk_core::model::{
            Chord, ChordRest, Duration, Lyrics, Measure, Note, Part, Segment, SegmentItem,
            SegmentType, Staff, Track,
        };
        let mut score = Score::new();
        let part = score.add_part(Part::new("Voice", "V."));
        let first = score.add_staff_with(part, Staff::new(part));
        let second = score.add_staff(part);
        let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
        for (index, tick) in [Fraction::ZERO, Fraction::QUARTER].into_iter().enumerate() {
            for (staff, lyrics) in [(first, false), (second, true)] {
                let note = score.add_note(Note::new(67, 14));
                let mut chord = Chord::default();
                chord.notes.push(note);
                let mut rest = ChordRest::chord(Duration::quarter());
                rest.kind = scoretk_core::model::ChordRestKind::Chord(chord);
                if lyrics {
                    let text = if index == 0 { "Gloriaaa" } else { "ri-aaaaa" };
                    rest.lyrics = vec![Lyrics::new(
                        0,
                        if index == 0 {
                            LyricsSyllabic::Begin
                        } else {
                            LyricsSyllabic::End
                        },
                        text,
                    )];
                }
                let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
                segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(rest));
                measure.add_segment(segment);
            }
        }
        score.add_measure(measure);
        let options = EngraveOptions::default();
        let metrics = TextMetrics::from_page(&crate::layout::PageSpec::default());
        let width = |atoms: &[Vec<MeasureAtom>]| -> i32 { atoms[1][0].width };
        let plain = width(&compute_with_metrics(&score, &options, metrics));
        score.staves[1].user_mag_percent = 50;
        let reduced = width(&compute_with_metrics(&score, &options, metrics));
        assert!(
            reduced <= plain,
            "a 50 % lyric part must reserve no more than the full-size one \
             ({reduced} > {plain})"
        );
        assert!(reduced > 0);
        // A runtime override reaches the atom pass through the same field.
        score.staves[1].user_mag_percent = 100;
        let overridden = EngraveOptions {
            part_mag_percent: vec![(0, 50)],
            ..EngraveOptions::default()
        };
        assert_eq!(
            width(&compute_with_metrics(&score, &overridden, metrics)),
            reduced,
            "part_mag_percent must size lyrics like the model magnitude"
        );
    }

    #[test]
    fn a_long_syllable_on_a_short_note_keeps_its_following_word_apart() {
        // "Ré" is a long syllable on an eighth note, "dem" follows it on the
        // next short note (`horizontalspacing.cpp:1216-1266`,
        // `:1583-1601`). The demand is recorded on the second segment; when
        // another staff starts that tick further right, aligning by the widest
        // absolute x swallowed the demand and the words overlapped (measured
        // on the private score: 5.68 sp became 3.48 sp).
        let lyric = |text: &str, syllabic| LyricAtom {
            verse: 0,
            text: String::from(text),
            stanza: None,
            syllabic,
            melisma: false,
            placement: Placement::Below,
            melisma_end: None,
        };
        let atom = |bases: Vec<i32>, words: Option<[LyricAtom; 2]>| {
            let width = *bases.last().unwrap() + 1500;
            let events = match words {
                Some([first, second]) => {
                    let mut events = Vec::new();
                    for (segment, word) in [first, second].into_iter().enumerate() {
                        let mut event = Atom::at_segment(
                            bases[segment],
                            AtomKind::Rest {
                                duration: 4,
                                dots: 0,
                                measure: false,
                            },
                            segment as u16,
                        );
                        event.lyrics.push(word);
                        events.push(event);
                    }
                    events
                }
                None => Vec::new(),
            };
            MeasureAtom {
                width,
                segment_bases: bases,
                events,
                ..Default::default()
            }
        };
        let all = align_staves(vec![
            vec![atom(
                vec![1000, 4000],
                Some([
                    lyric("Ré", LyricsSyllabic::Begin),
                    lyric("dem", LyricsSyllabic::Middle),
                ]),
            )],
            vec![atom(vec![3000, 5000], None)],
        ]);
        // The lyric-bearing staff's own span (3000) must survive even though
        // the other staff's absolute x at the second segment was only 5000.
        assert_eq!(all[0][0].segment_bases, vec![3000, 6000]);
        assert_eq!(all[1][0].segment_bases, vec![3000, 6000]);
        assert!(all[0][0].width >= 6000);
    }

    #[test]
    fn a_measure_filling_dotted_whole_rest_is_centred() {
        // The private score writes the S A rest of measure 1 as
        // `<durationType>whole</durationType><dots>1</dots>` in 12/8. Its
        // written duration fills the measure, and the 4.7.4 SVG centres it
        // after the header like the T B `<durationType>measure</durationType>`
        // rest. `measurelayout.cpp:1473-1482, 1501-1514`.
        use scoretk_core::model::{
            ChordRest, Duration, DurationType, Fraction, Measure, Part, Score, Segment,
            SegmentItem, SegmentType, Staff, Track,
        };
        let mut score = Score::new();
        let part = score.add_part(Part::new("S A", "S A"));
        let staff = score.add_staff_with(part, Staff::new(part));
        let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(12, 8));
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
        segment.set_element(
            Track::new(staff, 0),
            SegmentItem::ChordRest(ChordRest::rest(Duration::with_dots(DurationType::Whole, 1))),
        );
        measure.add_segment(segment);
        score.add_measure(measure);
        let metrics = TextMetrics::from_style(&score.engraving.style, 1.0);
        let atoms = compute_staff(&score, 0, None, metrics, None, false, true, false);
        assert!(
            atoms[0]
                .events
                .iter()
                .any(|event| matches!(event.kind, AtomKind::Rest { measure: true, .. })),
            "the dotted whole filling the 12/8 measure must be centred"
        );
    }

    #[test]
    fn a_shifted_voice_head_stays_inside_its_measure() {
        // Two voices on one staff with the same note: `calculateChordOffsets`
        // (`chordlayout.cpp:1887-2130`) shifts one head to the right. The
        // segment width must grow by that offset, otherwise the head crosses
        // the end bar line.
        use scoretk_core::model::{
            Chord, ChordRest, Duration, Fraction, Measure, Note, Part, Score, Segment, SegmentItem,
            SegmentType, Staff, Track,
        };
        let mut score = Score::new();
        let part = score.add_part(Part::new("Piano", "Pno."));
        let staff = score.add_staff_with(part, Staff::new(part));
        let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
        for voice in 0..2 {
            let note = score.add_note(Note::new(67, 14));
            let mut chord = Chord::default();
            chord.notes.push(note);
            let mut rest = ChordRest::chord(Duration::quarter());
            rest.kind = scoretk_core::model::ChordRestKind::Chord(chord);
            segment.set_element(Track::new(staff, voice), SegmentItem::ChordRest(rest));
        }
        measure.add_segment(segment);
        score.add_measure(measure);
        let metrics = TextMetrics::from_style(&score.engraving.style, 1.0);
        let atoms = compute_staff(&score, 0, None, metrics, None, false, true, false);
        let atom = &atoms[0];
        let right = atom
            .events
            .iter()
            .filter(|event| event.kind == AtomKind::Chord)
            .map(|event| event.x + glyph_width("noteheadBlack"))
            .max()
            .unwrap();
        assert!(
            right <= atom.width,
            "a voice-collision head at {right} must clear the bar line at {}",
            atom.width
        );
    }

    #[test]
    fn mmrest_shows_and_keeps_the_clef_at_the_end_of_its_last_measure() {
        // `MeasureLayout::createMMRest` (`measurelayout.cpp:277-301`) copies
        // the clef at the end of the last underlying measure onto the end of
        // the MMRest, so the change is drawn and stays in force.
        use scoretk_core::model::{
            Chord, ChordRest, Clef, ClefType, Duration, Measure, Note, Part, Segment, SegmentItem,
            SegmentType, Staff, Track,
        };
        let mut score = Score::new();
        let part = score.add_part(Part::new("B", "B."));
        let staff = score.add_staff_with(part, Staff::new(part));
        let track = Track::new(staff, 0);
        let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
        let mut seg = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
        seg.set_element(track, SegmentItem::Clef(Clef::new(ClefType::F)));
        measure.add_segment(seg);
        let mut seg = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
        seg.set_element(
            track,
            SegmentItem::ChordRest(ChordRest::rest(Duration::quarter())),
        );
        measure.add_segment(seg);
        score.add_measure(measure);

        // Two measures folded into the MMRest carried by the first one...
        let mut measure = Measure::new(1, Fraction::new(1, 1), Fraction::new(1, 1));
        measure.multi_measure_rest = Some(2);
        let mut seg = Segment::new(SegmentType::ChordRest, Fraction::new(1, 1), 1);
        seg.set_element(
            track,
            SegmentItem::ChordRest(ChordRest::rest(Duration::whole())),
        );
        measure.add_segment(seg);
        score.add_measure(measure);

        // ... whose last measure ends with a clef change to G.
        let mut measure = Measure::new(2, Fraction::new(2, 1), Fraction::new(1, 1));
        let mut seg = Segment::new(SegmentType::ChordRest, Fraction::new(2, 1), 1);
        seg.set_element(
            track,
            SegmentItem::ChordRest(ChordRest::rest(Duration::whole())),
        );
        measure.add_segment(seg);
        let mut seg = Segment::new(SegmentType::Clef, Fraction::new(3, 1), 1);
        seg.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
        measure.add_segment(seg);
        score.add_measure(measure);

        // The next measure holds B4: middle line under a G clef, far above F.
        let mut measure = Measure::new(3, Fraction::new(3, 1), Fraction::new(1, 1));
        let note = score.add_note(Note::new(71, tpc::B));
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut cr = ChordRest::chord(Duration::quarter());
        cr.kind = scoretk_core::model::ChordRestKind::Chord(chord);
        let mut seg = Segment::new(SegmentType::ChordRest, Fraction::new(3, 1), 1);
        seg.set_element(track, SegmentItem::ChordRest(cr));
        measure.add_segment(seg);
        score.add_measure(measure);

        let metrics = TextMetrics::from_style(&score.engraving.style, 1.0);
        let atoms = compute_staff(&score, 0, None, metrics, None, false, true, false);
        // The MMRest itself opens in F: its system header must stay F.
        assert_eq!(atoms[1].clef, ClefType::F);
        // The trailing G clef is drawn at the MMRest end...
        assert!(
            atoms[1].events.iter().any(|event| matches!(
                event.kind,
                AtomKind::Clef {
                    clef: ClefType::G,
                    ..
                }
            )),
            "the clef at the end of the last folded measure must be drawn"
        );
        // ... and the following measure is engraved with it.
        assert_eq!(atoms[2].clef, ClefType::G);
        let line = atoms[2]
            .events
            .iter()
            .find_map(|event| event.chord.as_ref())
            .unwrap()
            .notes[0]
            .line;
        assert_eq!(line, 4, "B4 is the middle line of a G staff");
        // The trailing clef is a segment of its own, after the rest segment:
        // the MMRest bar stops before it and the bar line follows it
        // (`getMeasureStartEndPos`, `measurelayout.cpp:1410-1413, 1433`).
        let bases = &atoms[1].segment_bases;
        let clef_segment = atoms[1]
            .events
            .iter()
            .find_map(|event| match event.kind {
                AtomKind::Clef {
                    clef: ClefType::G, ..
                } => Some(usize::from(event.segment)),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            clef_segment + 1,
            bases.len(),
            "the clef is the last segment"
        );
        let engraver = crate::Engraver::from_score(&score).expect("engraving");
        let page = engraver.page(0);
        use crate::display::{Geometry, ItemKind};
        let mut h_bar_end = i32::MIN;
        let mut clef_x = i32::MIN;
        let mut bars = Vec::new();
        for item in &page.items {
            match (item.kind, item.geometry) {
                (ItemKind::Rest, Geometry::Rect { x, w, .. }) if w > 10 * SP => {
                    h_bar_end = h_bar_end.max(x + w);
                }
                (ItemKind::Clef, Geometry::Glyph { x, .. }) => clef_x = clef_x.max(x),
                (ItemKind::BarLine, Geometry::Rect { x, .. }) => bars.push(x),
                _ => {}
            }
        }
        let bar_x = bars
            .into_iter()
            .filter(|&x| x > clef_x)
            .min()
            .expect("bar line after the clef");
        assert!(
            clef_x > h_bar_end,
            "the clef at {clef_x} must follow the MMRest bar ending at {h_bar_end}"
        );
        assert!(
            clef_x < bar_x,
            "the clef at {clef_x} must precede the measure bar line at {bar_x}"
        );
    }

    #[test]
    fn treble_note_lines_follow_the_staff() {
        // E4 is the bottom line (8), G4 the one above (6), F5 the top (0).
        let bottom = bottom_line_note(ClefType::G);
        assert_eq!(diatonic(tpc::E, 64), 30, "diatonic E4");
        assert_eq!(note_line(tpc::E, 64, bottom), 8);
        assert_eq!(note_line(tpc::G, 67, bottom), 6);
        assert_eq!(note_line(tpc::F, 77, bottom), 0);
        assert_eq!(note_line(tpc::C, 60, bottom), 10); // C4 needs a ledger line
    }

    #[test]
    fn bass_note_lines_follow_the_staff() {
        let bottom = bottom_line_note(ClefType::F);
        assert_eq!(note_line(tpc::G, 43, bottom), 8); // G2 bottom line
        assert_eq!(note_line(tpc::A, 57, bottom), 0); // A3 top line
    }

    #[test]
    fn auto_stem_direction_matches_musescore() {
        // A single high note gets a down stem, a low note an up stem.
        assert!(!auto_stem_up(&[0]));
        assert!(auto_stem_up(&[8]));
        // A symmetric chord (or a single note on the middle line) has no
        // net direction: `computeAutoStemDirection` returns 0 and the stem
        // points down (`chordlayout.cpp:1626-1642`).
        assert!(!auto_stem_up(&[2, 6]));
        assert!(!auto_stem_up(&[4]));
        // Two voices: even tracks up, odd tracks down (`chordlayout.cpp:1586`).
        assert!(stem_up(&[0], StemDirection::Auto, true, 0));
        assert!(!stem_up(&[0], StemDirection::Auto, true, 1));
    }

    #[test]
    fn duration_stretch_follows_the_4_7_4_spacing_slope() {
        // `horizontalspacing.cpp:805-812`: 1.5^log2(ticks/quarter).
        assert_eq!(duration_stretch(4, 0), 1024); // quarter
        assert_eq!(duration_stretch(3, 0), 1536); // half
        assert_eq!(duration_stretch(5, 0), 683); // eighth
        assert_eq!(duration_stretch(2, 0), 2304); // whole
        assert_eq!(duration_stretch(4, 1), 1298); // dotted quarter
    }

    #[test]
    fn track_parity_applies_only_to_overlapping_voices() {
        use scoretk_core::model::{
            Chord, ChordRest, Clef, ClefType, Fraction, Measure, Note, Part, Segment, SegmentItem,
            SegmentType, Staff, TimeSig, Track,
        };
        let score_with_voice = |voice_tick| {
            let mut score = Score::new();
            let part = score.add_part(Part::new("S", "S"));
            let staff_id = score.add_staff_with(part, Staff::new(part));
            let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
            let mut seg = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
            seg.set_element(
                Track::new(staff_id, 0),
                SegmentItem::Clef(Clef::new(ClefType::G)),
            );
            measure.add_segment(seg);
            let mut seg = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
            seg.set_element(
                Track::new(staff_id, 0),
                SegmentItem::TimeSig(TimeSig::new(4, 4)),
            );
            measure.add_segment(seg);
            for (voice, tick) in [(0, Fraction::ZERO), (1, voice_tick)] {
                let note = score.add_note(Note::new(88, 14));
                let mut chord = Chord::default();
                chord.notes.push(note);
                let mut cr = ChordRest::chord(scoretk_core::model::Duration::quarter());
                cr.kind = scoretk_core::model::ChordRestKind::Chord(chord);
                let mut seg = Segment::new(SegmentType::ChordRest, tick, 1);
                seg.set_element(Track::new(staff_id, voice), SegmentItem::ChordRest(cr));
                measure.add_segment(seg);
            }
            score.add_measure(measure);
            score
        };
        // A second voice on another beat: `Measure::hasVoices` is false at
        // the first chord's tick, so a high note keeps its automatic down
        // stem (`measure.cpp:2360-2419`, `chordlayout.cpp:1584-1588`).
        let sequential = compute(&score_with_voice(Fraction::new(1, 4)));
        let chord = sequential[0][0]
            .events
            .iter()
            .find(|event| event.voice == 0 && event.chord.is_some())
            .unwrap();
        assert!(!chord.chord.as_ref().unwrap().stem_up);
        // At the same tick the two voices overlap: track 0 is forced up.
        let overlapping = compute(&score_with_voice(Fraction::ZERO));
        let chord = overlapping[0][0]
            .events
            .iter()
            .find(|event| event.voice == 0 && event.chord.is_some())
            .unwrap();
        assert!(chord.chord.as_ref().unwrap().stem_up);
    }

    /// One 4/4 measure on a treble staff: `items` are `(voice, quarter,
    /// element)`; `ties` ties the first two notes added.
    fn voices_score(items: &[(u8, i64, VoiceItem)], tie: bool) -> Score {
        use scoretk_core::model::{
            Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, GraceChord,
            GraceType, Measure, Note, Part, Segment, SegmentItem, SegmentType, Staff, TimeSig,
            Track,
        };
        let mut score = Score::new();
        let part = score.add_part(Part::new("S", "S"));
        let staff_id = score.add_staff_with(part, Staff::new(part));
        let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
        let mut seg = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
        seg.set_element(
            Track::new(staff_id, 0),
            SegmentItem::Clef(Clef::new(ClefType::G)),
        );
        measure.add_segment(seg);
        let mut seg = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
        seg.set_element(
            Track::new(staff_id, 0),
            SegmentItem::TimeSig(TimeSig::new(4, 4)),
        );
        measure.add_segment(seg);
        let mut notes = alloc::vec::Vec::new();
        for &(voice, quarter, item) in items {
            let mut cr = ChordRest::chord(Duration::quarter());
            match item {
                VoiceItem::Note(pitch, tpc, grace) => {
                    let id = score.add_note(Note::new(pitch, tpc));
                    notes.push(id);
                    let mut chord = Chord::default();
                    chord.notes.push(id);
                    if grace {
                        let mut small =
                            GraceChord::new(GraceType::Acciaccatura, Duration::eighth());
                        let small_note = score.add_note(Note::new(64, 18));
                        small.chord_mut().notes.push(small_note);
                        chord.grace_chords.push(small);
                    }
                    cr.kind = ChordRestKind::Chord(chord);
                }
                VoiceItem::Rest { visible } => {
                    cr = ChordRest::rest(Duration::quarter());
                    if let ChordRestKind::Rest(rest) = &mut cr.kind {
                        rest.visible = visible;
                    }
                }
            }
            let mut seg = Segment::new(SegmentType::ChordRest, Fraction::new(quarter, 4), 1);
            seg.set_element(Track::new(staff_id, voice), SegmentItem::ChordRest(cr));
            measure.add_segment(seg);
        }
        if tie {
            score.notes[notes[0].index()].tie_forward = Some(notes[1]);
            score.notes[notes[1].index()].tie_back = Some(notes[0]);
        }
        score.add_measure(measure);
        score
    }

    #[derive(Clone, Copy)]
    enum VoiceItem {
        /// `(pitch, tpc, with a grace note)`.
        Note(u8, i8, bool),
        Rest {
            visible: bool,
        },
    }

    /// Stem direction of each chord atom as `(voice, grace, up)`.
    fn stems(score: &Score) -> alloc::vec::Vec<(u32, bool, bool)> {
        compute(score)[0][0]
            .events
            .iter()
            .filter_map(|event| {
                let chord = event.chord.as_ref()?;
                Some((event.voice, chord.grace, chord.stem_up))
            })
            .collect()
    }

    /// E4 (auto stem up) and F5 (auto stem down) on a treble staff.
    const LOW: VoiceItem = VoiceItem::Note(64, 18, false);
    const HIGH: VoiceItem = VoiceItem::Note(77, 13, false);

    #[test]
    fn a_second_voice_chord_alone_has_voices() {
        // `measure.cpp:2373` scans from voice 2, the chord's own included,
        // so parity applies (`chordlayout.cpp:1584-1589`).
        assert_eq!(
            stems(&voices_score(&[(1, 0, LOW)], false)),
            [(1, false, false)]
        );
        // Also next to a first voice sounding on another beat.
        let score = voices_score(&[(0, 0, LOW), (1, 1, LOW)], false);
        assert_eq!(stems(&score), [(0, false, true), (1, false, false)]);
    }

    #[test]
    fn the_spacing_stem_direction_uses_the_same_test() {
        let score = voices_score(&[(1, 0, LOW)], false);
        let (track, cr) = score.measures[0]
            .segments
            .iter()
            .flat_map(|segment| segment.iter_elements())
            .find_map(|(track, item)| match item {
                scoretk_core::model::SegmentItem::ChordRest(cr) => Some((track, cr)),
                _ => None,
            })
            .unwrap();
        let ChordRestKind::Chord(chord) = &cr.kind else {
            panic!("a chord");
        };
        let voice = u32::from(track.voice());
        let spans = [(voice, 0, 480)];
        let bottom = bottom_line_note(ClefType::G);
        assert!(!chord_stem_up(
            chord, cr, &score, bottom, 0, voice, &spans, None, None
        ));
    }

    #[test]
    fn voices_are_only_those_sounding_and_visible() {
        // The second voice is absent under the first chord: automatic rule.
        let score = voices_score(&[(0, 0, HIGH), (1, 1, LOW)], false);
        assert_eq!(stems(&score)[0], (0, false, false));
        // An invisible rest does not count (`measure.cpp:2411`).
        let hidden = VoiceItem::Rest { visible: false };
        let score = voices_score(&[(0, 0, HIGH), (1, 0, hidden)], false);
        assert_eq!(stems(&score), [(0, false, false)]);
        let shown = VoiceItem::Rest { visible: true };
        let score = voices_score(&[(0, 0, HIGH), (1, 0, shown)], false);
        assert_eq!(stems(&score), [(0, false, true)]);
    }

    #[test]
    fn a_grace_note_follows_the_voices_of_the_staff() {
        let graced = VoiceItem::Note(64, 18, true);
        // Second voice alone: grace and main chord both point down.
        let score = voices_score(&[(1, 0, graced)], false);
        assert_eq!(stems(&score), [(1, true, false), (1, false, false)]);
        // First voice alone: the grace note keeps pointing up.
        let score = voices_score(&[(0, 0, graced)], false);
        assert_eq!(stems(&score), [(0, true, true), (0, false, true)]);
    }

    #[test]
    fn a_tie_with_voices_goes_on_the_stem_side() {
        // `slurtielayout.cpp:3025-3029`.
        let tie_up = |voice| {
            let score = voices_score(&[(voice, 0, LOW), (voice, 1, LOW)], true);
            compute(&score)[0][0].curves[0].up
        };
        assert!(!tie_up(0), "opposite the up stem");
        assert!(!tie_up(1), "on the down stem of the second voice");
        assert!(tie_up(2), "on the up stem of the third voice");
    }

    #[test]
    fn stem_creation_follows_the_4_7_4_duration_table() {
        // `durationtype.cpp:222-241`: the long note has a stem, breve and
        // whole (even dotted) do not, every shorter duration does.
        assert!(has_stem(0)); // V_LONG
        assert!(!has_stem(1)); // V_BREVE
        assert!(!has_stem(2)); // V_WHOLE, including a dotted whole
        assert!(has_stem(3)); // V_HALF
        assert!(has_stem(4)); // V_QUARTER
        assert!(has_stem(12)); // V_1024TH
    }

    #[test]
    fn stem_length_is_at_least_shortest() {
        assert_eq!(
            stem_length(&[4], &["noteheadBlack"], true, 4, 0, false),
            3072
        ); // one stem shortening
        assert_eq!(
            stem_length(&[0], &["noteheadBlack"], true, 4, 0, false),
            2560
        ); // shortestStem
    }

    #[test]
    fn stem_reaches_the_middle_line_from_outside_the_staff() {
        // `stemlayout.cpp:122-159`: a stem starting 2.5 sp above the top
        // line is extended by 3.5 sp so that its far end reaches the middle
        // line. Without the extension it would stop 1.5 sp short of it.
        assert_eq!(
            stem_length(&[-10], &["noteheadBlack"], false, 4, 0, false),
            28 * 256
        );
        // A stem starting 2 sp below the bottom line gains 0.5 sp.
        assert_eq!(
            stem_length(&[12], &["noteheadBlack"], true, 4, 0, false),
            16 * 256
        );
        // A note inside the staff only gets the shortening rule: 3 sp.
        assert_eq!(
            stem_length(&[4], &["noteheadBlack"], false, 4, 0, false),
            12 * 256
        );
    }

    #[test]
    fn stem_length_matches_calc_default_stem_length_for_normal_notes() {
        // Sweep lines -6..=14, both stem directions, 0..=4 beams and both
        // beamed and hooked (traditional) states, for magnitude 1. The table
        // follows `StemLayout::calcDefaultStemLength` (`stemlayout.cpp:42-160`)
        // with the notehead's SMuFL stem anchors (`stemUpSE` 40 / `stemDownNW`
        // -42, `dom/note.cpp:1163-1175`) and the traditional-hook cap of one
        // quarter space (`stemlayout.cpp:390-391`): hooked lines outside the
        // staff are one quarter space (256) longer than with the old cap of
        // two (for example 3328 instead of 3072).
        const EXPECTED: [i32; 420] = [
            5120, 4608, 4096, 3584, 3584, 3584, 3584, 3584, 3584, 3328, 3072, 2816, 2560, 2560,
            2560, 2560, 2560, 2560, 2560, 2560, 2560, 5120, 4608, 4096, 3584, 3584, 3584, 3584,
            3584, 3584, 3328, 3328, 3328, 3328, 3328, 3328, 3328, 3328, 3328, 3328, 3328, 3328,
            5120, 4608, 4096, 3584, 3584, 3584, 3584, 3584, 3584, 3328, 3328, 3328, 3328, 3328,
            3328, 3328, 3328, 3328, 3328, 3328, 3328, 5120, 4608, 4096, 3584, 3584, 3584, 3584,
            3584, 3584, 3328, 3328, 3328, 3328, 3328, 3328, 3328, 3328, 3328, 3328, 3328, 3328,
            5120, 4608, 4096, 3584, 3584, 3584, 3584, 3584, 3584, 3328, 3328, 3328, 3328, 3328,
            3328, 3328, 3328, 3328, 3328, 3328, 3328, 2560, 2560, 2560, 2560, 2560, 2560, 2560,
            2560, 2560, 2816, 3072, 3328, 3584, 3584, 3584, 3584, 3584, 3584, 4096, 4608, 5120,
            3328, 3328, 3328, 3328, 3328, 3328, 3328, 3328, 3328, 3328, 3328, 3328, 3584, 3584,
            3584, 3584, 3584, 3584, 4096, 4608, 5120, 3328, 3328, 3328, 3328, 3328, 3328, 3328,
            3328, 3328, 3328, 3328, 3328, 3584, 3584, 3584, 3584, 3584, 3584, 4096, 4608, 5120,
            3328, 3328, 3328, 3328, 3328, 3328, 3328, 3328, 3328, 3328, 3328, 3328, 3584, 3584,
            3584, 3584, 3584, 3584, 4096, 4608, 5120, 3328, 3328, 3328, 3328, 3328, 3328, 3328,
            3328, 3328, 3328, 3328, 3328, 3584, 3584, 3584, 3584, 3584, 3584, 4096, 4608, 5120,
            5120, 4608, 4096, 3584, 3584, 3584, 3584, 3584, 3584, 3328, 3072, 2816, 2560, 2560,
            2560, 2560, 2560, 2560, 2560, 2560, 2560, 5120, 4608, 4096, 3584, 3328, 3584, 3328,
            3584, 3328, 3072, 3072, 3072, 2816, 2816, 2816, 2816, 2816, 2816, 2816, 2816, 2816,
            5120, 4608, 4096, 3584, 3328, 3584, 3328, 3584, 3328, 3584, 3328, 3328, 3328, 3328,
            3328, 3328, 3328, 3328, 3328, 3328, 3328, 6144, 5632, 5120, 4608, 4096, 4096, 4096,
            4096, 4096, 4096, 4096, 4096, 3840, 3840, 3840, 3840, 3840, 3840, 3840, 3840, 3840,
            6656, 6144, 5888, 5888, 5376, 4608, 4608, 4608, 4608, 4608, 4608, 4608, 4608, 4608,
            4608, 4608, 4608, 4608, 4608, 4608, 4608, 2560, 2560, 2560, 2560, 2560, 2560, 2560,
            2560, 2560, 2816, 3072, 3328, 3584, 3584, 3584, 3584, 3584, 3584, 4096, 4608, 5120,
            2816, 2816, 2816, 2816, 2816, 2816, 2816, 2816, 2816, 3072, 3072, 3072, 3328, 3584,
            3328, 3584, 3328, 3584, 4096, 4608, 5120, 3328, 3328, 3328, 3328, 3328, 3328, 3328,
            3328, 3328, 3328, 3328, 3584, 3328, 3584, 3328, 3584, 3328, 3584, 4096, 4608, 5120,
            3840, 3840, 3840, 3840, 3840, 3840, 3840, 3840, 3840, 4096, 4096, 4096, 4096, 4096,
            4096, 4096, 4096, 4608, 5120, 5632, 6144, 4608, 4608, 4608, 4608, 4608, 4608, 4608,
            4608, 4608, 4608, 4608, 4608, 4608, 4608, 4608, 4608, 5376, 5888, 5888, 6144, 6656,
        ];
        let mut values = Vec::with_capacity(EXPECTED.len());
        for beamed in [false, true] {
            for up in [false, true] {
                for beams in 0..=4u8 {
                    for line in -6..=14 {
                        values.push(stem_length(
                            &[line],
                            &["noteheadBlack"],
                            up,
                            4 + beams,
                            beams,
                            beamed,
                        ));
                    }
                }
            }
        }
        assert_eq!(values, EXPECTED);
    }

    #[test]
    fn grace_stem_length_uses_the_small_magnitude_rules() {
        // linked-ties: middle line, up stem, one beam (hook), grace magnitude
        // 717/1024. `8 - 14 * 0.7 = -1.8 > -3`: no reduction; the stem part is
        // `14/4 * 0.7 = 2.45 sp` from the note centre, chord height 0.
        let stem = stem_length_mag(
            &[4],
            &["noteheadBlack"],
            true,
            5,
            1,
            false,
            crate::grace::GRACE_MAG,
        );
        assert_eq!(stem, 2510);
    }

    #[test]
    fn voice_collisions_follow_the_up_down_chord_rules() {
        let head = glyph_width("noteheadBlack");
        let chord = |_voice, up, line, dots| CollisionChord {
            hidden: false,
            up,
            low: line,
            high: line,
            dots,
            duration: 4,
            notes: 1,
            head_width: head,
        };
        // A shared unison keeps one notehead x (same value, same head type,
        // no differing dots): `chordlayout.cpp:1946-2004` (`shareHeads`).
        let unison = [chord(0, true, 4, 0), chord(1, false, 4, 0)];
        assert_eq!(
            voice_collision_offsets(&unison, Strokes::default()),
            alloc::vec![0, 0]
        );
        // Differing value (black vs white) does not fuse: the down-stem
        // chord shifts (`chordlayout.cpp:2114-2117`).
        let mut diff_value = [chord(0, true, 4, 0), chord(1, false, 4, 0)];
        diff_value[1].duration = 3;
        diff_value[1].head_width = glyph_width("noteheadHalf");
        assert_ne!(
            voice_collision_offsets(&diff_value, Strokes::default()),
            alloc::vec![0, 0]
        );
        // Differing dots do not fuse (`chordlayout.cpp:2112-2117`).
        let diff_dots = [chord(0, true, 4, 0), chord(1, false, 4, 1)];
        assert_ne!(
            voice_collision_offsets(&diff_dots, Strokes::default()),
            alloc::vec![0, 0]
        );
        // A second: the down-stem chord shifts so that both stems align.
        let second = [chord(0, true, 4, 0), chord(1, false, 5, 0)];
        assert_eq!(
            voice_collision_offsets(&second, Strokes::default()),
            alloc::vec![0, head - Strokes::default().stem_width]
        );
        // An overlap that cannot share heads: when the down voice carries
        // the dot, the down-stem chord shifts (`chordlayout.cpp:2114-2117`).
        let overlap = [chord(0, true, 4, 0), chord(1, false, 4, 1)];
        assert_eq!(
            voice_collision_offsets(&overlap, Strokes::default()),
            alloc::vec![0, head + 154]
        );
        // Branch 1 (`chordlayout.cpp:2112-2113`): up carries the dot, down
        // does not -> up shifts by 0.1 sp.
        let overlap_up = [chord(0, true, 4, 1), chord(1, false, 4, 0)];
        assert_eq!(
            voice_collision_offsets(&overlap_up, Strokes::default()),
            alloc::vec![head + SP / 10, 0]
        );
        // Branch 3 (`chordlayout.cpp:2116-2117`): overlapping notes (not a
        // true unison, separation < 0) that cannot share heads shift the
        // up-stem chord by 0.15 sp.
        let overlap_sep = [chord(0, true, 4, 0), chord(1, false, 3, 1)];
        // down note on line 3, up note on line 4 -> separation = 3 - 4 = -1
        let mut overlap_sep = overlap_sep;
        overlap_sep[0].low = 4;
        overlap_sep[1].high = 3;
        assert_eq!(
            voice_collision_offsets(&overlap_sep, Strokes::default()),
            alloc::vec![head + 154, 0]
        );
        // Overlap (separation < 0) with a dotted up voice: the first branch
        // `chordlayout.cpp:2112-2113` wins and shifts the up-stem chord by
        // 0.1 sp, not by the 0.15 sp of the unison/fallback branches.
        let overlap_up_sep = [chord(0, true, 4, 1), chord(1, false, 3, 0)];
        assert_eq!(
            voice_collision_offsets(&overlap_up_sep, Strokes::default()),
            alloc::vec![head + SP / 10, 0]
        );
    }

    #[test]
    fn shared_heads_unison_rules() {
        // Widest head of a chord, as `layoutChords2` returns it
        // (`chordlayout.cpp:2316-2426`): a whole is wider than a black head.
        let head_width = |duration| match duration_head_type(duration) {
            NoteHeadType::Breve => glyph_width("noteheadDoubleWhole"),
            NoteHeadType::Whole => glyph_width("noteheadWhole"),
            NoteHeadType::Half => glyph_width("noteheadHalf"),
            _ => glyph_width("noteheadBlack"),
        };
        let chord = |_voice, up, line, dots, duration| CollisionChord {
            hidden: false,
            up,
            low: line,
            high: line,
            dots,
            duration,
            notes: 1,
            head_width: head_width(duration),
        };
        // Black heads of the same type share one head, whatever the exact
        // value: quarter + eighth (`TDuration::headType` is HEAD_QUARTER for
        // both, `durationtype.cpp:164-199`).
        let noire_croche = [chord(0, true, 4, 0, 4), chord(1, false, 4, 0, 5)];
        assert!(shared_unison(&noire_croche));
        assert_eq!(
            voice_collision_offsets(&noire_croche, Strokes::default()),
            alloc::vec![0, 0]
        );
        // Two half notes and two quarters keep their shared head.
        let blanches = [chord(0, true, 4, 0, 3), chord(1, false, 4, 0, 3)];
        assert!(shared_unison(&blanches));
        assert_eq!(
            voice_collision_offsets(&blanches, Strokes::default()),
            alloc::vec![0, 0]
        );
        let noires = [chord(0, true, 4, 0, 4), chord(1, false, 4, 0, 4)];
        assert!(shared_unison(&noires));
        assert_eq!(
            voice_collision_offsets(&noires, Strokes::default()),
            alloc::vec![0, 0]
        );
        // Two whole notes are stemless: `shareHeads` refuses
        // (`chordlayout.cpp:1997-2003`) and the down voice moves by the real
        // whole-note width plus 0.15 sp (`:2114-2115`).
        let rondes = [chord(0, true, 4, 0, 2), chord(1, false, 4, 0, 2)];
        assert!(!shared_unison(&rondes));
        assert_eq!(
            voice_collision_offsets(&rondes, Strokes::default()),
            alloc::vec![0, glyph_width("noteheadWhole") + 154]
        );
        // A whole and a half are both white but of different head types:
        // no sharing either.
        let ronde_blanche = [chord(0, true, 4, 0, 2), chord(1, false, 4, 0, 3)];
        assert!(!shared_unison(&ronde_blanche));
        assert_eq!(
            voice_collision_offsets(&ronde_blanche, Strokes::default()),
            alloc::vec![0, glyph_width("noteheadWhole") + 154]
        );
        // Differing dots: not shared -> offset preserved.
        let diff_dots = [chord(0, true, 4, 0, 4), chord(1, false, 4, 1, 4)];
        assert!(!shared_unison(&diff_dots));
        assert_ne!(
            voice_collision_offsets(&diff_dots, Strokes::default()),
            alloc::vec![0, 0]
        );
    }

    #[test]
    fn whole_note_unison_between_voices_keeps_two_heads() {
        // End to end through `compute_staff`: two whole notes in two voices at
        // the same tick must not be fused into one head, and the down voice
        // is shifted by the whole-note width plus 0.15 sp.
        use scoretk_core::model::{
            Chord, ChordRest, Duration, DurationType, Measure, Note, Part, Segment, SegmentItem,
            SegmentType, Staff, Track,
        };
        let mut score = Score::new();
        let part = score.add_part(Part::new("S", "S"));
        let staff = score.add_staff_with(part, Staff::new(part));
        let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
        for voice in 0..2 {
            let note = score.add_note(Note::new(60, 14));
            let mut chord = Chord::default();
            chord.notes.push(note);
            let mut cr = ChordRest::chord(Duration::new(DurationType::Whole));
            cr.kind = ChordRestKind::Chord(chord);
            segment.set_element(Track::new(staff, voice), SegmentItem::ChordRest(cr));
        }
        measure.add_segment(segment);
        score.add_measure(measure);
        let metrics = TextMetrics::from_style(&score.engraving.style, 1.0);
        let atoms = compute_staff(&score, 0, None, metrics, None, false, true, false);
        let chords: Vec<_> = atoms[0]
            .events
            .iter()
            .filter_map(|event| event.chord.as_ref().map(|chord| (event.x, chord)))
            .collect();
        assert_eq!(chords.len(), 2);
        assert!(
            chords.iter().all(|(_, chord)| !chord.shared_head),
            "both whole-note heads are visible"
        );
        assert_eq!(
            chords[1].0 - chords[0].0,
            glyph_width("noteheadWhole") + 154,
            "the down voice clears the whole-note head plus 0.15 sp"
        );
    }

    #[test]
    fn default_beam_groups_split_compound_metres_into_beats() {
        // `groups.cpp:43-100`: 12/8 and 6/8 start new groups after three
        // eighths, 9/8 after three, 3/2 after half-note beats.
        let compound = BeamGroups::from_time_sig(&scoretk_core::model::TimeSig::new(12, 8));
        assert!(compound.nodes.contains(&(12, 0x111)));
        assert!(compound.nodes.contains(&(24, 0x111)));
        assert_eq!(
            beam_mode_for(BeamMode::Auto, false, (5, 0), 0, 0, &compound, None),
            BeamMode::Begin
        );
        assert_eq!(
            beam_mode_for(BeamMode::Auto, false, (5, 0), 240, 240, &compound, None),
            BeamMode::Mid
        );
        assert_eq!(
            beam_mode_for(BeamMode::Auto, false, (5, 0), 720, 240, &compound, None),
            BeamMode::Begin
        );
        for (numerator, denominator, stop) in [(6, 8, 12), (9, 8, 24), (3, 2, 8)] {
            let groups = BeamGroups::from_time_sig(&scoretk_core::model::TimeSig::new(
                numerator,
                denominator,
            ));
            assert!(groups.nodes.iter().any(|&(pos, action)| pos == stop
                && action == if denominator == 2 { 0x110 } else { 0x111 }));
        }
        // An explicit `<Groups>` node overrides the default table.
        let mut explicit = scoretk_core::model::TimeSig::new(12, 8);
        explicit.groups = Some(alloc::vec![(240, 0x111)]);
        let groups = BeamGroups::from_time_sig(&explicit);
        assert_eq!(groups.nodes, alloc::vec![(4, 0x111)]);
        // Rests with automatic mode are not beamed; an explicit mode still is.
        assert_eq!(
            beam_mode_for(BeamMode::Auto, true, (5, 0), 240, 240, &compound, None),
            BeamMode::None
        );
        assert_eq!(
            beam_mode_for(BeamMode::Mid, true, (5, 0), 240, 240, &compound, None),
            BeamMode::Mid
        );
    }

    #[test]
    fn sixteenths_crossing_a_quarter_break_the_beam_in_four_four() {
        // `encantada.ly:58`: `r8 e16 f16 g8 f16 e16 d16 c16 b4.`. The eighth
        // on beat 2 has 16ths on both sides: `Groups::actualBeamMode`
        // (`groups.cpp:168-197, 233-255`) recomputes its mode with the shortest
        // duration of the surrounding beats, i.e. `Groups::beamMode(480, 16th)`
        // = BEGIN on the `4/4` node `{ 8, 0x110 }` (`groups.cpp:71`).
        let groups = BeamGroups::from_time_sig(&scoretk_core::model::TimeSig::new(4, 4));
        let e = |duration, dots, tick| (false, duration, dots, tick, BeamMode::Auto);
        let modes = beam_modes_for_voice(
            &[
                e(6, 0, 240),
                e(6, 0, 360),
                e(5, 0, 480),
                e(6, 0, 720),
                e(6, 0, 840),
            ],
            4,
            &groups,
        );
        assert_eq!(
            modes,
            vec![
                BeamMode::Mid,
                BeamMode::Mid,
                BeamMode::Begin,
                BeamMode::Mid,
                BeamMode::Mid
            ]
        );
    }

    #[test]
    fn eighths_stay_beamed_by_half_measure_in_four_four() {
        // `groups.cpp:71`: only the node `{ 16, 0x111 }` breaks eighths, so a
        // plain run of eighths crosses beats 2 and 4 and breaks at the middle
        // of the measure — no quarter break may be added to that case.
        let groups = BeamGroups::from_time_sig(&scoretk_core::model::TimeSig::new(4, 4));
        let e = |tick| (false, 5, 0, tick, BeamMode::Auto);
        let modes = beam_modes_for_voice(
            &[0, 240, 480, 720, 960, 1200, 1440, 1680].map(e),
            4,
            &groups,
        );
        assert_eq!(
            modes,
            vec![
                BeamMode::Begin,
                BeamMode::Mid,
                BeamMode::Mid,
                BeamMode::Mid,
                BeamMode::Begin,
                BeamMode::Mid,
                BeamMode::Mid,
                BeamMode::Mid
            ]
        );
    }

    #[test]
    fn compound_metre_breaks_at_the_dotted_beat_not_at_the_quarter() {
        // `groups.cpp:87-89`: 6/8 nodes are `{ 8, 0x200 }` and `{ 12, 0x111 }`;
        // `groups.cpp:173, 230` restricts the beat-subdivision check to
        // `denominator() == 4`, so tick 480 is not a break here.
        let groups = BeamGroups::from_time_sig(&scoretk_core::model::TimeSig::new(6, 8));
        let e = |rest, duration, dots, tick| (rest, duration, dots, tick, BeamMode::Auto);
        let modes = beam_modes_for_voice(
            &[
                e(true, 5, 0, 0),
                e(false, 6, 0, 240),
                e(false, 6, 0, 360),
                e(false, 5, 0, 480),
                e(false, 6, 0, 720),
                e(false, 6, 0, 840),
                e(false, 6, 0, 960),
                e(false, 6, 0, 1080),
                e(false, 4, 0, 1200),
            ],
            8,
            &groups,
        );
        assert_eq!(
            modes,
            vec![
                BeamMode::None,
                BeamMode::Mid,
                BeamMode::Mid,
                BeamMode::Mid,
                BeamMode::Begin,
                BeamMode::Mid,
                BeamMode::Mid,
                BeamMode::Mid,
                BeamMode::None
            ]
        );
    }

    #[test]
    fn three_four_sixteenths_break_at_each_beat() {
        // `groups.cpp:67-69`: the 3/4 nodes `{ 8, 0x111 }`, `{ 16, 0x111 }`
        // start a new beam at every quarter, for 16ths as well as eighths.
        let groups = BeamGroups::from_time_sig(&scoretk_core::model::TimeSig::new(3, 4));
        let e = |tick| (false, 6, 0, tick, BeamMode::Auto);
        let modes = beam_modes_for_voice(
            &[0, 120, 240, 360, 480, 600, 720, 840, 960, 1080, 1200, 1320].map(e),
            4,
            &groups,
        );
        assert_eq!(
            modes,
            vec![
                BeamMode::Begin,
                BeamMode::Mid,
                BeamMode::Mid,
                BeamMode::Mid,
                BeamMode::Begin,
                BeamMode::Mid,
                BeamMode::Mid,
                BeamMode::Mid,
                BeamMode::Begin,
                BeamMode::Mid,
                BeamMode::Mid,
                BeamMode::Mid
            ]
        );
    }

    fn stem_gap(first: (u8, i8), second: (u8, i8), dur: DurationType, beam: bool) -> i32 {
        use scoretk_core::model::{
            Chord, ChordRest, Duration, Fraction, Measure, Note, Part, Score, Segment, SegmentItem,
            SegmentType, Staff, TimeSig, Track,
        };
        let mut score = Score::new();
        let part = score.add_part(Part::new("P", "P."));
        let staff = score.add_staff_with(part, Staff::new(part));
        let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
        let mut ts = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
        ts.set_element(
            Track::new(staff, 0),
            SegmentItem::TimeSig(TimeSig::new(4, 4)),
        );
        measure.add_segment(ts);
        for (index, (pitch, tpcv)) in [first, second].into_iter().enumerate() {
            let note = score.add_note(Note::new(pitch, tpcv));
            let mut chord = Chord::default();
            chord.notes.push(note);
            let mut cr = ChordRest::chord(Duration::new(dur));
            if !beam {
                cr.engraving.beam_mode = scoretk_core::model::BeamMode::None;
            }
            cr.kind = scoretk_core::model::ChordRestKind::Chord(chord);
            let tick = if index == 0 {
                Fraction::ZERO
            } else if dur == DurationType::Eighth {
                Fraction::new(1, 8)
            } else {
                Fraction::new(1, 4)
            };
            let mut seg = Segment::new(SegmentType::ChordRest, tick, 1);
            seg.set_element(Track::new(staff, 0), SegmentItem::ChordRest(cr));
            measure.add_segment(seg);
        }
        score.add_measure(measure);
        let metrics = TextMetrics::from_style(&score.engraving.style, 1.0);
        let atoms = compute_staff(&score, 0, None, metrics, None, false, true, false);
        atoms[0].segment_bases[2] - atoms[0].segment_bases[1]
    }

    #[test]
    fn stem_spacing_up_to_down_matches_same_direction() {
        use scoretk_core::model::{tpc, DurationType};
        let up_down = stem_gap((60, tpc::C), (77, tpc::F), DurationType::Quarter, true);
        let up_up = stem_gap((60, tpc::C), (60, tpc::C), DurationType::Quarter, true);
        assert_eq!(
            up_down, up_up,
            "up->down must not carry a stem-direction spacing correction"
        );
    }

    #[test]
    fn stem_spacing_down_to_up_matches_same_direction() {
        use scoretk_core::model::{tpc, DurationType};
        let down_up = stem_gap((77, tpc::F), (60, tpc::C), DurationType::Quarter, true);
        let up_up = stem_gap((60, tpc::C), (60, tpc::C), DurationType::Quarter, true);
        assert_eq!(
            down_up, up_up,
            "down->up must not carry a stem-direction spacing correction"
        );
    }

    #[test]
    fn stem_spacing_same_direction_unchanged() {
        use scoretk_core::model::{tpc, DurationType};
        let up_up = stem_gap((60, tpc::C), (60, tpc::C), DurationType::Quarter, true);
        let up_down = stem_gap((60, tpc::C), (77, tpc::F), DurationType::Quarter, true);
        assert_eq!(
            up_up, up_down,
            "same direction and opposite direction gaps must be equal"
        );
    }

    #[test]
    fn system_wide_shortest_drives_segment_stretch() {
        // Port of `Segment::shortestChordRest()` used by
        // `HorizontalSpacing::computeSegmentDurationStretch`
        // (`horizontalspacing.cpp:755-787`): a whole-measure rest on one
        // staff must not widen a segment that carries sixteenths on another.
        use scoretk_core::model::{
            Chord, ChordRest, Clef, ClefType, Duration, Measure, Note, Part, Segment, SegmentItem,
            SegmentType, Staff, Track,
        };
        let mut score = Score::new();
        let part = score.add_part(Part::new("P", "P"));
        score.add_staff_with(part, Staff::new(part));
        score.add_staff_with(part, Staff::new(part));
        let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 4));
        let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
        clef.set_element(
            Track::from_raw(0),
            SegmentItem::Clef(Clef::new(ClefType::G)),
        );
        clef.set_element(
            Track::from_raw(4),
            SegmentItem::Clef(Clef::new(ClefType::G)),
        );
        measure.add_segment(clef);
        for i in 0..4 {
            let mut seg = Segment::new(SegmentType::ChordRest, Fraction::new(i, 16), 1);
            let note = score.add_note(Note::new(67, 14));
            let mut chord = Chord::default();
            chord.notes.push(note);
            let mut cr =
                ChordRest::chord(Duration::new(scoretk_core::model::DurationType::Sixteenth));
            cr.kind = scoretk_core::model::ChordRestKind::Chord(chord);
            seg.set_element(Track::from_raw(0), SegmentItem::ChordRest(cr));
            if i == 0 {
                seg.set_element(
                    Track::from_raw(4),
                    SegmentItem::ChordRest(ChordRest::rest(Duration::quarter())),
                );
            }
            measure.add_segment(seg);
        }
        score.add_measure(measure);
        let options = EngraveOptions::default();
        let spec = crate::layout::PageSpec::from_score_with_options(&score, &options);
        let atoms = compute_with_metrics(&score, &options, TextMetrics::from_page(&spec));
        let w = atoms[0][0].width;
        assert!(
            w < 18 * 1024,
            "width too wide (quarter-stretch leak): {:.2} sp",
            w as f64 / 1024.0
        );
    }

    #[test]
    fn mmrest_stretch_uses_time_signature_base() {
        // `horizontalspacing.cpp:773-803`: base = timeSig, not a fixed 4/4.
        // 30 bars in 3/4 => (3 + min(28,8)) / 4 = 11/4 in whole notes.
        let stretch = mmrest_stretch(30, 3, 4, 1.5);
        // pow(1.5, log2(11)) * 1024 ≈ 4164
        assert!((4000..=4300).contains(&stretch), "stretch={stretch}");
        let four_four = mmrest_stretch(30, 4, 4, 1.5);
        assert!(
            stretch < four_four,
            "3/4 ({stretch}) must be < 4/4 ({four_four})"
        );
    }

    /// `Measure::no()` of each measure of a minimal four-four rest score.
    fn measure_numbering(specs: &[(bool, bool, i32)]) -> alloc::vec::Vec<i32> {
        use scoretk_core::model::{
            ChordRest, Duration, Measure, Part, Segment, SegmentItem, SegmentType, Staff, Track,
        };
        let mut score = Score::new();
        let part = score.add_part(Part::new("Voice", "V."));
        score.add_staff_with(part, Staff::new(part));
        for (index, &(section_break, keeps_numbering, offset)) in specs.iter().enumerate() {
            let mut measure =
                Measure::new(index, Fraction::new(index as i64, 1), Fraction::new(4, 4));
            measure.section_break_before = section_break;
            measure.section_keeps_numbering = keeps_numbering;
            measure.number_offset = offset;
            let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
            segment.set_element(
                Track::from_raw(0),
                SegmentItem::ChordRest(ChordRest::rest(Duration::whole())),
            );
            measure.add_segment(segment);
            score.add_measure(measure);
        }
        let options = EngraveOptions::default();
        let spec = crate::layout::PageSpec::from_score_with_options(&score, &options);
        let atoms = compute_with_metrics(&score, &options, TextMetrics::from_page(&spec));
        atoms[0].iter().map(|atom| atom.numbering).collect()
    }

    #[test]
    fn measure_number_restarts_at_one_after_a_section_break() {
        // `MeasureLayout::adjustMeasureNo` (`measurelayout.cpp:1197-1200`):
        // a section break with `startWithMeasureOne` resets the counter.
        let numbering = measure_numbering(&[
            (false, false, 0),
            (false, false, 0),
            (false, false, 0),
            (true, false, 0),
            (false, false, 0),
        ]);
        assert_eq!(numbering, vec![0, 1, 2, 0, 1]);
    }

    #[test]
    fn a_section_break_can_keep_the_measure_numbering() {
        // `LayoutBreak::startWithMeasureOne` false: no reset.
        let numbering = measure_numbering(&[
            (false, false, 0),
            (false, false, 0),
            (false, false, 0),
            (true, true, 0),
            (false, false, 0),
        ]);
        assert_eq!(numbering, vec![0, 1, 2, 3, 4]);
    }

    #[test]
    fn measure_number_offset_is_added_and_can_be_negative() {
        // `adjustMeasureNo` (`measurelayout.cpp:1191`):
        // `measureNo += m->noOffset()`. The offset enters the running counter
        // even when it is negative, as with a part extracted from measure 3.
        assert_eq!(
            measure_numbering(&[(false, false, 0), (false, false, 2), (false, false, 0)]),
            vec![0, 3, 4]
        );
        assert_eq!(
            measure_numbering(&[(false, false, 0), (false, false, -2), (false, false, 0)]),
            vec![0, -1, 0]
        );
    }

    #[test]
    fn a_multi_measure_rest_ends_with_the_bar_line_of_its_last_measure() {
        // `MeasureLayout::createMMRest` (`measurelayout.cpp:243-275`): the
        // generated MMRest gets the end bar line segment of the last underlying
        // measure, not the one of the first measure where the atom is built.
        use scoretk_core::model::{
            BarLine, BarLineType, ChordRest, Duration, Measure, Part, Segment, SegmentItem,
            SegmentType, Staff, Track,
        };
        let mut score = Score::new();
        let part = score.add_part(Part::new("Voice", "V."));
        score.add_staff_with(part, Staff::new(part));
        for index in 0..4 {
            let mut measure =
                Measure::new(index, Fraction::new(index as i64, 1), Fraction::new(4, 4));
            if index == 0 {
                measure.multi_measure_rest = Some(3);
            }
            let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
            segment.set_element(
                Track::from_raw(0),
                SegmentItem::ChordRest(ChordRest::rest(Duration::whole())),
            );
            measure.add_segment(segment);
            // The double bar closing the MMRest is carried by its last
            // underlying measure (here measure 2), as a trailing BarLine
            // segment like the witness.
            if index == 2 {
                let mut segment = Segment::new(SegmentType::BarLine, Fraction::new(4, 4), 1);
                segment.set_element(
                    Track::from_raw(0),
                    SegmentItem::BarLine(BarLine {
                        kind: BarLineType::Double,
                        ..Default::default()
                    }),
                );
                measure.add_segment(segment);
            }
            score.add_measure(measure);
        }
        let options = EngraveOptions::default();
        let spec = crate::layout::PageSpec::from_score_with_options(&score, &options);
        let atoms = compute_with_metrics(&score, &options, TextMetrics::from_page(&spec));
        assert_eq!(atoms[0][0].mm_rest_count, 3);
        assert_eq!(
            atoms[0][0].end_bar,
            BarCode(2),
            "the MMRest must end with the double bar of measure 2"
        );
    }

    #[test]
    fn a_multi_measure_rest_keeps_only_the_breaks_of_its_last_measure() {
        // `MeasureLayout::createMMRest` (`measurelayout.cpp:235-236`):
        // `mmrMeasure->setPageBreak(lastMeasure->pageBreak());
        //  mmrMeasure->setLineBreak(lastMeasure->lineBreak());` -- a break on an
        // intermediate folded measure is swallowed by the MMRest.
        use scoretk_core::model::{
            ChordRest, Duration, Measure, Part, Segment, SegmentItem, SegmentType, Staff, Track,
        };
        let line_break_after_mmrest = |break_index: usize| {
            let mut score = Score::new();
            let part = score.add_part(Part::new("Voice", "V."));
            score.add_staff_with(part, Staff::new(part));
            for index in 0..5 {
                let mut measure =
                    Measure::new(index, Fraction::new(index as i64, 1), Fraction::new(4, 4));
                if index == 0 {
                    measure.multi_measure_rest = Some(3);
                }
                let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
                segment.set_element(
                    Track::from_raw(0),
                    SegmentItem::ChordRest(ChordRest::rest(Duration::whole())),
                );
                measure.add_segment(segment);
                if index == break_index {
                    measure.line_break = true;
                }
                score.add_measure(measure);
            }
            let options = EngraveOptions::default();
            let spec = crate::layout::PageSpec::from_score_with_options(&score, &options);
            let atoms = compute_with_metrics(&score, &options, TextMetrics::from_page(&spec));
            atoms[0][0].line_break
        };
        // Measures 0..3 fold into one MMRest: a break on measure 1 is dropped.
        assert!(
            !line_break_after_mmrest(1),
            "a break inside the MMRest must not end the system"
        );
        // A break on the last folded measure (2) still ends the system.
        assert!(
            line_break_after_mmrest(2),
            "the last measure's break is kept"
        );
    }

    #[test]
    fn an_empty_staff_advances_by_the_shared_segment_width() {
        // // Port of `HorizontalSpacing::spaceSegments`
        // (`horizontalspacing.cpp:262-327`): one segment list and one x
        // cursor for the whole system, so a staff with nothing at a tick adds
        // no shape demand of its own, but the segment's duration gap
        // (`chordRestSegmentNaturalWidth`, `:730-745`) still moves it: the
        // empty staff keeps the running staff's grid. Reserving nothing
        // collapsed long notes onto their first tick (Minuit chrétien); a
        // fixed 1.5 sp per empty tick inflated every gap (Douce nuit).
        use scoretk_core::model::{
            Chord, ChordRest, Duration, Fraction, Measure, Note, Part, Score, Segment, SegmentItem,
            SegmentType, Staff, Track,
        };
        let mut score = Score::new();
        let running_part = score.add_part(Part::new("Running", "R."));
        let running = score.add_staff_with(running_part, Staff::new(running_part));
        let sparse_part = score.add_part(Part::new("Sparse", "S."));
        let sparse = score.add_staff_with(sparse_part, Staff::new(sparse_part));
        let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
        for index in 0..4 {
            let note = score.add_note(Note::new(67, 14));
            let mut chord = Chord::default();
            chord.notes.push(note);
            let mut cr = ChordRest::chord(Duration::quarter());
            cr.kind = scoretk_core::model::ChordRestKind::Chord(chord);
            let mut segment = Segment::new(SegmentType::ChordRest, Fraction::new(index, 4), 2);
            segment.set_element(Track::new(running, 0), SegmentItem::ChordRest(cr));
            measure.add_segment(segment);
        }
        // The sparse staff only sounds at tick 0; every later segment is
        // empty for it.
        let note = score.add_note(Note::new(60, 14));
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut cr = ChordRest::chord(Duration::whole());
        cr.kind = scoretk_core::model::ChordRestKind::Chord(chord);
        measure.segments[0].set_element(Track::new(sparse, 0), SegmentItem::ChordRest(cr));
        score.add_measure(measure);
        let metrics = TextMetrics::from_style(&score.engraving.style, 1.0);
        let running_bases = compute_staff(
            &score,
            running.index(),
            None,
            metrics,
            None,
            false,
            true,
            false,
        )[0]
        .segment_bases
        .clone();
        let sparse_bases = compute_staff(
            &score,
            sparse.index(),
            None,
            metrics,
            None,
            false,
            true,
            false,
        )[0]
        .segment_bases
        .clone();
        assert!(sparse_bases.len() > 1);
        // The sparse staff's whole head is centred on the nominal width, so
        // its chord origin starts half the excess to the right
        // (`centreChords`, `chordlayout.cpp:1839-1868`); its later empty
        // segments keep the same gaps as the running staff.
        let centring = (glyph_width("noteheadWhole") - glyph_width("noteheadBlack")) / 2;
        assert_eq!(sparse_bases[0], running_bases[0] + centring);
        let sparse_gaps: Vec<i32> = sparse_bases
            .windows(2)
            .map(|pair| pair[1] - pair[0])
            .collect();
        let running_gaps: Vec<i32> = running_bases
            .windows(2)
            .map(|pair| pair[1] - pair[0])
            .collect();
        assert_eq!(
            sparse_gaps, running_gaps,
            "an empty staff must keep the shared segment gap"
        );
    }

    #[test]
    fn a_sparse_staff_does_not_widen_a_measure_of_running_notes() {
        // // Port of `HorizontalSpacing::spaceSegments`
        // (`horizontalspacing.cpp:262-327`): one segment list and one x
        // cursor for the whole system, shared by the staves. A staff holding
        // a whole-measure rest, and a hidden staff's rhythm that only creates
        // empty segments, must not add width between two notes of the running
        // staff: the second note keeps the x it has without them.
        use scoretk_core::model::{
            Chord, ChordRest, Duration, DurationType, Fraction, Measure, Note, Part, Score,
            Segment, SegmentItem, SegmentType, Staff, Track,
        };
        // `extra` adds a hidden staff with 32nds on every 32nd tick.
        let build = |extra: bool| {
            let mut score = Score::new();
            let running_part = score.add_part(Part::new("Running", "R."));
            let running = score.add_staff_with(running_part, Staff::new(running_part));
            let rest_part = score.add_part(Part::new("Rest", "R."));
            let rest = score.add_staff_with(rest_part, Staff::new(rest_part));
            let hidden = if extra {
                let hidden_part = score.add_part(Part::new("Hidden", "H."));
                Some(score.add_staff_with(hidden_part, Staff::new(hidden_part)))
            } else {
                None
            };
            let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 4));
            let ticks: Vec<usize> = if extra { (0..8).collect() } else { vec![0, 2] };
            for index in ticks {
                let mut segment =
                    Segment::new(SegmentType::ChordRest, Fraction::new(index as i64, 32), 3);
                if let Some(hidden) = hidden {
                    let note = score.add_note(Note::new(67, 14));
                    let mut chord = Chord::default();
                    chord.notes.push(note);
                    let mut cr = ChordRest::chord(Duration::new(DurationType::ThirtySecond));
                    cr.kind = scoretk_core::model::ChordRestKind::Chord(chord);
                    segment.set_element(Track::new(hidden, 0), SegmentItem::ChordRest(cr));
                }
                // The running staff sounds twice, on the 16th grid.
                if index % 2 == 0 && index < 4 {
                    let note = score.add_note(Note::new(60, 14));
                    let mut chord = Chord::default();
                    chord.notes.push(note);
                    let mut cr = ChordRest::chord(Duration::new(DurationType::Sixteenth));
                    cr.kind = scoretk_core::model::ChordRestKind::Chord(chord);
                    segment.set_element(Track::new(running, 0), SegmentItem::ChordRest(cr));
                }
                // The sparse staff only holds a whole-measure rest.
                if index == 0 {
                    segment.set_element(
                        Track::new(rest, 0),
                        SegmentItem::ChordRest(ChordRest::rest(Duration::measure())),
                    );
                }
                measure.add_segment(segment);
            }
            score.add_measure(measure);
            if let Some(hidden) = hidden {
                score.staves[hidden.index()].visible = false;
            }
            score
        };
        let sparse = build(false);
        let dense = build(true);
        let metrics = TextMetrics::from_style(&sparse.engraving.style, 1.0);
        let sparse = compute_with_metrics(&sparse, &EngraveOptions::default(), metrics);
        let dense = compute_with_metrics(&dense, &EngraveOptions::default(), metrics);
        // The second 16th of the running staff is at tick 1/16.
        assert_eq!(
            dense[0][0].segment_bases[2], sparse[0][0].segment_bases[1],
            "empty segments between two notes must not move the second note"
        );
    }

    #[test]
    fn a_tuplet_atom_keeps_the_raw_actual_and_normal_notes() {
        // `Tuplet::ratio()` holds the raw `<actualNotes>`/`<normalNotes>`
        // (`dom/tuplet.cpp:590-592,626-630`; `types/fraction.h:54-60`):
        // 4:4 must reach the layout as 4/4, not reduced to 1/1.
        use scoretk_core::model::{Fraction, Tuplet};
        let mut score = Score::new();
        let mut tuplet = Tuplet::new(
            Fraction::ONE,
            Fraction::new(1, 8),
            Fraction::ZERO,
            Fraction::new(1, 2),
        );
        tuplet.actual_notes = 4;
        tuplet.normal_notes = 4;
        let id = score.add_tuplet(tuplet);
        let atom = tuplet_atom(&score, id);
        assert_eq!((atom.ratio_num, atom.ratio_den), (4, 4));
    }

    #[test]
    fn a_measure_rest_in_12_8_lasts_the_whole_measure() {
        // // Port of `ChordRest::actualTicks` (`durationelement.cpp:108-117`)
        // through `Segment::shortestChordRest` (`segment.cpp:2905-2921`): a
        // measure rest lasts to the end of the measure. In 12/8 it is 2880
        // ticks, not the whole note's 1920, so it spaces like the dotted whole
        // note that fills the same measure.
        use scoretk_core::model::{
            Chord, ChordRest, Duration, DurationType, Fraction, Measure, Note, Part, Score,
            Segment, SegmentItem, SegmentType, Staff, Track,
        };
        let build = |rest: bool| {
            let mut score = Score::new();
            let part = score.add_part(Part::new("Only", "O."));
            let staff = score.add_staff_with(part, Staff::new(part));
            let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(3, 2));
            let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 2);
            let mut cr = if rest {
                ChordRest::rest(Duration::new(DurationType::Measure))
            } else {
                ChordRest::chord(Duration::new(DurationType::Whole))
            };
            cr.duration.dots = u8::from(!rest);
            if !rest {
                let note = score.add_note(Note::new(60, 14));
                let mut chord = Chord::default();
                chord.notes.push(note);
                cr.kind = scoretk_core::model::ChordRestKind::Chord(chord);
            }
            segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(cr));
            measure.add_segment(segment);
            score.add_measure(measure);
            score
        };
        let metrics = |score: &Score| TextMetrics::from_style(&score.engraving.style, 1.0);
        let rest = build(true);
        let whole = build(false);
        let rest = compute_with_metrics(&rest, &EngraveOptions::default(), metrics(&rest));
        let whole = compute_with_metrics(&whole, &EngraveOptions::default(), metrics(&whole));
        // The dotted whole note centres a one-width wider head on the
        // nominal width, extending 24 units further right
        // (`centreChords`, `chordlayout.cpp:1839-1868`): its segment is that
        // much wider than a measure rest, but the duration stretch is the same.
        let centring = (glyph_width("noteheadWhole") - glyph_width("noteheadBlack")) / 2;
        assert_eq!(
            whole[0][0].width,
            rest[0][0].width + centring,
            "a 12/8 measure rest must space as a full measure"
        );
    }
}
