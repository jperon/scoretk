// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/tdraw.cpp:177` and
// `paint.cpp:38-70` of MuseScore Studio 4.7.4 (tag v4.7.4), Copyright
// (C) MuseScore Limited and others, modified (rewritten in Rust) in 2026:
// the typed `EngravingItem` draw dispatch is replaced by one display-list item
// type with a kind, a SMuFL glyph and a rectangle.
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

//! Page-local display list, in fixed-point 1/1024 staff space.

use alloc::vec::Vec;

use scoretk_smufl::{units_to_fixed, GLYPHS};

use crate::identity::{NoteIdentity, NoteSourceRange, SourceRef};

/// The role of an item, used by the SVG backend's class attribute and by the
/// geometric oracle to identify noteheads, stems and bar lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ItemKind {
    StaffLine,
    BarLine,
    Stem,
    LedgerLine,
    Notehead,
    Rest,
    Clef,
    Accidental,
    TimeSig,
    Dot,
    Flag,
    Beam,
    /// Title, subtitle, measure numbers and other Edwin text.
    Text,
    /// One Edwin glyph of a lyric syllable or its hyphen/melisma line. Kept
    /// apart from other text for the south-skyline padding of
    /// `LyricsLayout::addToSkyline` (`lyricslayout.cpp:704-742`).
    Lyrics,
    /// Square choir bracket or curved piano brace.
    Bracket,
    /// Short or long instrument name at the left of a system.
    InstrumentName,
    /// Repeat marker: a segno/coda glyph or a text such as `Fine`/`To Coda`.
    Marker,
    /// Jump text such as `D.S.`, `D.C.` or `D.S. al Fine`.
    Jump,
    /// A `<dynamics>` direction: a SMuFL `dynamic*` glyph
    /// (`TDraw::draw(Dynamic*)`, `tdraw.cpp:1216-1219`).
    Dynamic,
    /// A `<metronome>` or tempo `<words>` direction: bold Edwin text and,
    /// when the markup carries one, a SMuFL metronome note
    /// (`TDraw::draw(TempoText*)`, `tdraw.cpp:3068`).
    Tempo,
    /// A `<breath-mark>` or caesura: one SMuFL symbol
    /// (`TDraw::draw(Breath*)`, `tdraw.cpp:1154-1159`).
    Breath,
    /// A point d'orgue (`TDraw::draw(Fermata*)`, `tdraw.cpp:229`).
    Fermata,
    /// Free `<words>` text (`StaffText`, `Expression` or `SystemText`),
    /// drawn as Edwin text (`TDraw::drawTextBase`, `tdraw.cpp:1221-1224`).
    StaffText,
    /// Instrument-change marking (`InstrumentChange`), drawn as Edwin text
    /// (`TDraw::drawTextBase`, `tdraw.cpp:1221-1224`).
    InstrumentChange,
    /// Chord symbol (`Harmony`), drawn above the staff in the chord-symbol
    /// font (`TDraw::draw(Harmony*)`, `tdraw.cpp:1234-1240`).
    Harmony,
    /// Stanza number at the left of the first syllable of a lyric line
    /// (`LilyPond \set stanza`, kept as `Lyrics::verse` in the model).
    Stanza,
    /// Rehearsal mark (`TLayout::layoutRehearsalMark`, `tlayout.cpp:3462`).
    RehearsalMark,
    /// Volta label (`TLayout::layoutVoltaSegment`, `tlayout.cpp:6498`).
    Volta,
    /// Tie between two noteheads (`TDraw::draw(Tie*)`).
    Tie,
    /// Phrasing slur (`TDraw::draw(Slur*)`).
    Slur,
    /// Chord articulation: one SMuFL symbol
    /// (`TDraw::draw(Articulation*)`).
    Articulation,
    /// Chord ornament symbol (`TDraw::draw(Ornament*)`); its accidentals
    /// are `Accidental` items.
    Ornament,
    /// Fingering of a note, as Edwin text (`TDraw::draw(Fingering*)`).
    Fingering,
    /// Figured bass, as MScoreBC glyphs (`TDraw::draw(FiguredBassItem*)`).
    FiguredBass,
    /// N-olet: its number as Edwin text and/or its bracket
    /// (`TDraw::draw(const Tuplet*)`, `tdraw.cpp:3263-3300`).
    Tuplet,
    /// One stroke or tip of a hairpin (`TDraw::draw(HairpinSegment*)`).
    Hairpin,
    /// One glyph or stroke of an ottava (`TDraw::draw(OttavaSegment*)`).
    Ottava,
    /// One symbol or stroke of a pedal (`TDraw::draw(PedalSegment*)`).
    Pedal,
    /// One symbol of a trill line (`TDraw::draw(TrillSegment*)`).
    Trill,
    /// A parenthesis curve (`ParenthesisLayout::createPathAndShape`).
    Parenthesis,
    /// A text line (`TDraw::drawTextLineBaseSegment`): its texts and strokes.
    TextLine,
    /// One glyph or stroke of an arpeggio (`TDraw::draw(Arpeggio*)`).
    Arpeggio,
    /// One bar of a tremolo through a stem.
    TremoloSingleChord,
    /// One stroke of a tremolo between two chords.
    TremoloTwoChord,
    GlissandoSegment,
    /// A fall, doit, plop or scoop (`TDraw::draw(const ChordLine*)`,
    /// `tdraw.cpp:1161-1179`).
    ChordLine,
    /// A fretboard diagram (`TDraw::draw(const FretDiagram*)`,
    /// `tdraw.cpp:1331-1515`): its nuts, strings, frets, dots, markers,
    /// barres and numbers.
    FretDiagram,
    /// The slashed stem of an acciaccatura (`TDraw::draw(const StemSlash*)`,
    /// `tdraw.cpp:2866-2872`).
    StemSlash,
}

impl ItemKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::StaffLine => "StaffLines",
            Self::BarLine => "BarLine",
            Self::Stem => "Stem",
            Self::LedgerLine => "LedgerLine",
            Self::Notehead => "Note",
            Self::Rest => "Rest",
            Self::Clef => "Clef",
            Self::Accidental => "Accidental",
            Self::TimeSig => "TimeSig",
            Self::Dot => "NoteDot",
            Self::Flag => "Hook",
            Self::Beam => "Beam",
            Self::Text => "Text",
            Self::Lyrics => "Lyrics",
            Self::Bracket => "Bracket",
            Self::InstrumentName => "InstrumentName",
            Self::Marker => "Marker",
            Self::Jump => "Jump",
            Self::Dynamic => "Dynamic",
            Self::Tempo => "Tempo",
            Self::Breath => "Breath",
            Self::Fermata => "Fermata",
            Self::StaffText => "StaffText",
            Self::InstrumentChange => "InstrumentChange",
            Self::Harmony => "Harmony",
            Self::Stanza => "Stanza",
            Self::RehearsalMark => "RehearsalMark",
            Self::Volta => "Volta",
            Self::Tie => "Tie",
            Self::Slur => "Slur",
            Self::Articulation => "Articulation",
            Self::Ornament => "Ornament",
            Self::Fingering => "Fingering",
            Self::FiguredBass => "FiguredBass",
            Self::Tuplet => "Tuplet",
            Self::Hairpin => "HairpinSegment",
            Self::Ottava => "OttavaSegment",
            Self::Pedal => "PedalSegment",
            Self::Trill => "TrillSegment",
            Self::Parenthesis => "Parenthesis",
            Self::TextLine => "TextLineSegment",
            Self::Arpeggio => "Arpeggio",
            Self::TremoloSingleChord => "TremoloSingleChord",
            Self::TremoloTwoChord => "TremoloTwoChord",
            Self::GlissandoSegment => "GlissandoSegment",
            Self::ChordLine => "ChordLine",
            Self::FretDiagram => "FretDiagram",
            Self::StemSlash => "StemSlash",
        }
    }
}

/// A filled tie/slur outline, in fixed-point staff spaces.
///
/// The outline is one cubic Bézier from `start` to `end` (controls `c1`,
/// `c2`) closed by its return edge (controls `back2`, `back1`), i.e.
/// `M start C c1 c2 end C back2 back1 start Z`. The two edges meet at the
/// endpoints, so the shape tapers to a point there like a real tie.
// Port of the `PainterPath` of `SlurTieLayout::computeBezier`
// (`slurtielayout.cpp:2638-2720` for ties, `:2723-2862` for slurs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CurvePath {
    pub start: (i32, i32),
    pub end: (i32, i32),
    pub c1: (i32, i32),
    pub c2: (i32, i32),
    pub back1: (i32, i32),
    pub back2: (i32, i32),
    /// Pen width of the contour stroke painted around the filled outline
    /// (`SlurSegment::endWidth`, `dom/slur.cpp:347-350`; `tdraw.cpp:2666` and
    /// `:3112`); zero for a plain filled outline (hairpin `niente` ring,
    /// rehearsal-mark frame corners).
    pub stroke: i32,
}

impl CurvePath {
    /// Axis-aligned box: the control hull contains the curve.
    pub fn bbox(self) -> (i32, i32, i32, i32) {
        let points = [
            self.start, self.end, self.c1, self.c2, self.back1, self.back2,
        ];
        let mut left = i32::MAX;
        let mut top = i32::MAX;
        let mut right = i32::MIN;
        let mut bottom = i32::MIN;
        for (x, y) in points {
            left = left.min(x);
            top = top.min(y);
            right = right.max(x);
            bottom = bottom.max(y);
        }
        (left, top, right, bottom)
    }
}

/// Geometry of one item: a SMuFL glyph, its quadratic outline, or a rectangle.
///
/// `Glyph` and `Path` both reference `scoretk-smufl::GLYPHS` by index; the
/// raster backend expands the stored quadratic edges, and the SVG backend can
/// either emit a `<path>` or reference a definition. Lines (staff, stems,
/// ledger, bar lines) are pixel-snapped rectangles, not paths (plan §4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Geometry {
    Glyph {
        glyph: u16,
        x: i32,
        y: i32,
        /// Staff magnitude in 1/1024 (`EngravingItem::mag`, 1024 = 1.0).
        /// Only the outline is scaled: the segment x is shared by all staves.
        mag: i32,
    },
    Path {
        glyph: u16,
        x: i32,
        y: i32,
        mag: i32,
    },
    Rect {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    },
    /// A slanted beam: the top edge runs `(x1,y1) → (x2,y2)`, the bottom
    /// edge is `beamWidth` lower (`beamlayout.cpp:1215-1216`,
    /// `createBeamSegment`). // Port of `tdraw.cpp`'s beam polygon.
    Beam {
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        width: i32,
    },
    /// One Edwin glyph of a text run: `codepoint` indexes the generated
    /// Latin subset in `scoretk-smufl`, `size` is the font em in fixed staff
    /// spaces (1/1024), and `x`/`y` are the glyph's pen origin and baseline.
    Text {
        codepoint: u16,
        x: i32,
        y: i32,
        size: i32,
        bold: bool,
        /// `FontStyle::Italic` of the text style (`types.h`, bit 1).
        italic: bool,
    },
    /// A SMuFL glyph stretched to a given box, used for the piano brace
    /// (`tdraw.cpp:1088-1105` scales the `brace` symbol to the bracket
    /// height). `x`/`y` are the translation of the font outline and
    /// `sx`/`sy` are 1/1024 scale factors.
    Scaled {
        glyph: u16,
        x: i32,
        y: i32,
        sx: i32,
        sy: i32,
    },
    /// A filled tie or slur outline.
    Curve(CurvePath),
    /// An open cubic Bézier stroke, used by a chord line: `TLayout::
    /// layoutChordLine` builds the path with `cubicTo` (`tlayout.cpp:1546-1559`)
    /// and `TDraw::draw(const ChordLine*)` strokes it (`tdraw.cpp:1161-1172`).
    /// Coordinates are fixed-point staff spaces, y growing downward.
    Stroke {
        start: (i32, i32),
        c1: (i32, i32),
        c2: (i32, i32),
        end: (i32, i32),
        /// Stroke width in fixed-point staff spaces.
        width: i32,
    },
    /// A SMuFL glyph turned about its origin, as the `painter->rotate` of
    /// arpeggios and wavy glissandos (`tdraw.cpp`). `cos`/`sin` are the
    /// rotation in 1/1024, clockwise on the page (y down).
    Rotated {
        glyph: u16,
        x: i32,
        y: i32,
        mag: i32,
        cos: i32,
        sin: i32,
    },
    /// A straight stroke with flat or round caps (`Painter::drawLine` with
    /// `PenCapStyle::FlatCap`/`RoundCap` in `TDraw::draw(const FretDiagram*)`,
    /// `tdraw.cpp:1331-1515`): crosses, triangle dots, markers and barres.
    Line {
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        width: i32,
        round_cap: bool,
    },
    /// An ellipse inside `(x, y, w, h)`: filled when `stroke == 0`, else an
    /// outline of that pen width (`drawEllipse` of fret dots and circle
    /// markers, `tdraw.cpp:1408-1437`).
    Ellipse {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        stroke: i32,
    },
    /// A footprint with no ink: the diagram's layout shape
    /// (`TLayout::layoutFretDiagram`, `tlayout.cpp:2417-2465`), used for
    /// autoplace and vertical skylines without drawing anything.
    Box {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    },
}

/// Turns a page offset (y down) by a rotation given in 1/1024.
pub fn rotate((x, y): (i32, i32), cos: i32, sin: i32) -> (i32, i32) {
    let part = |value: i64| (value / 1024) as i32;
    (
        part(i64::from(x) * i64::from(cos) - i64::from(y) * i64::from(sin)),
        part(i64::from(x) * i64::from(sin) + i64::from(y) * i64::from(cos)),
    )
}

/// One drawable element of a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayItem {
    pub kind: ItemKind,
    pub geometry: Geometry,
    /// Compact reference to the source element: system, measure ordinal,
    /// staff, part and, for note-level items, the stable note identity.
    /// Stamped by `DisplayList::push` from the list's current context.
    pub source: SourceRef,
    /// Left out of every skyline. `Autoplace::autoplaceMeasureElement`
    /// (`autoplace.cpp:136-198`) only adds an item inside
    /// `if (item->autoplace())`: a n-olet with `<autoplace>0` does not count.
    pub skyline_ignored: bool,
    /// First drawn glyph of a `TextFragment`: `TextLayout::layoutTextBlock`
    /// (`textlayout.cpp:300-373`) gives a `TextBase` shape one rectangle per
    /// fragment, never a box spanning two distinct texts. Set by the text
    /// emitters on the first glyph of every run.
    pub text_fragment_start: bool,
}

impl DisplayItem {
    pub const fn glyph(kind: ItemKind, glyph: u16, x: i32, y: i32) -> Self {
        Self {
            kind,
            geometry: Geometry::Glyph {
                glyph,
                x,
                y,
                mag: 1024,
            },
            source: SourceRef::none(),
            skyline_ignored: false,
            text_fragment_start: false,
        }
    }

    pub const fn path(kind: ItemKind, glyph: u16, x: i32, y: i32) -> Self {
        Self {
            kind,
            geometry: Geometry::Path {
                glyph,
                x,
                y,
                mag: 1024,
            },
            source: SourceRef::none(),
            skyline_ignored: false,
            text_fragment_start: false,
        }
    }

    /// A glyph drawn at a non-unit staff magnitude. Port of
    /// `EngravingItem::mag()` (`engravingitem.cpp:2911-2918`) and
    /// `Staff::staffMag` (`staff.cpp:991-1004`): only the outline scales,
    /// the shared segment x does not.
    pub const fn glyph_mag(kind: ItemKind, glyph: u16, x: i32, y: i32, mag: i32) -> Self {
        Self {
            kind,
            geometry: Geometry::Glyph { glyph, x, y, mag },
            source: SourceRef::none(),
            skyline_ignored: false,
            text_fragment_start: false,
        }
    }

    /// Quadratic outline at a non-unit staff magnitude.
    pub const fn path_mag(kind: ItemKind, glyph: u16, x: i32, y: i32, mag: i32) -> Self {
        Self {
            kind,
            geometry: Geometry::Path { glyph, x, y, mag },
            source: SourceRef::none(),
            skyline_ignored: false,
            text_fragment_start: false,
        }
    }

    pub const fn rect(kind: ItemKind, x: i32, y: i32, w: i32, h: i32) -> Self {
        Self {
            kind,
            geometry: Geometry::Rect { x, y, w, h },
            source: SourceRef::none(),
            skyline_ignored: false,
            text_fragment_start: false,
        }
    }

    pub const fn beam(kind: ItemKind, x1: i32, y1: i32, x2: i32, y2: i32, width: i32) -> Self {
        Self {
            kind,
            geometry: Geometry::Beam {
                x1,
                y1,
                x2,
                y2,
                width,
            },
            source: SourceRef::none(),
            skyline_ignored: false,
            text_fragment_start: false,
        }
    }

    pub const fn text(
        kind: ItemKind,
        codepoint: u16,
        x: i32,
        y: i32,
        size: i32,
        bold: bool,
    ) -> Self {
        Self::text_styled(kind, codepoint, x, y, size, bold, false)
    }

    /// Text run with an explicit italic flag (`mmRestRangeFontStyle`).
    #[allow(clippy::too_many_arguments)] // same fields as the geometry
    pub const fn text_styled(
        kind: ItemKind,
        codepoint: u16,
        x: i32,
        y: i32,
        size: i32,
        bold: bool,
        italic: bool,
    ) -> Self {
        Self {
            kind,
            geometry: Geometry::Text {
                codepoint,
                x,
                y,
                size,
                bold,
                italic,
            },
            source: SourceRef::none(),
            skyline_ignored: false,
            text_fragment_start: false,
        }
    }

    pub const fn scaled(glyph: u16, x: i32, y: i32, sx: i32, sy: i32) -> Self {
        Self {
            kind: ItemKind::Bracket,
            geometry: Geometry::Scaled {
                glyph,
                x,
                y,
                sx,
                sy,
            },
            source: SourceRef::none(),
            skyline_ignored: false,
            text_fragment_start: false,
        }
    }

    /// A straight stroke with flat or round caps.
    #[allow(clippy::too_many_arguments)] // geometry fields
    pub const fn line(
        kind: ItemKind,
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        width: i32,
        round_cap: bool,
    ) -> Self {
        Self {
            kind,
            geometry: Geometry::Line {
                x1,
                y1,
                x2,
                y2,
                width,
                round_cap,
            },
            source: SourceRef::none(),
            skyline_ignored: false,
            text_fragment_start: false,
        }
    }

    /// A filled or stroked ellipse.
    pub const fn ellipse(kind: ItemKind, x: i32, y: i32, w: i32, h: i32, stroke: i32) -> Self {
        Self {
            kind,
            geometry: Geometry::Ellipse { x, y, w, h, stroke },
            source: SourceRef::none(),
            skyline_ignored: false,
            text_fragment_start: false,
        }
    }

    /// A skyline-only footprint (`Geometry::Box`).
    pub const fn footprint(kind: ItemKind, x: i32, y: i32, w: i32, h: i32) -> Self {
        Self {
            kind,
            geometry: Geometry::Box { x, y, w, h },
            source: SourceRef::none(),
            skyline_ignored: false,
            text_fragment_start: false,
        }
    }

    /// A filled tie/slur outline.
    pub const fn curve(kind: ItemKind, path: CurvePath) -> Self {
        Self {
            kind,
            geometry: Geometry::Curve(path),
            source: SourceRef::none(),
            skyline_ignored: false,
            text_fragment_start: false,
        }
    }

    /// An open cubic stroke (`TDraw::draw(const ChordLine*)`,
    /// `tdraw.cpp:1161-1172`).
    pub const fn stroke(
        kind: ItemKind,
        start: (i32, i32),
        c1: (i32, i32),
        c2: (i32, i32),
        end: (i32, i32),
        width: i32,
    ) -> Self {
        Self {
            kind,
            geometry: Geometry::Stroke {
                start,
                c1,
                c2,
                end,
                width,
            },
            source: SourceRef::none(),
            skyline_ignored: false,
            text_fragment_start: false,
        }
    }

    /// Moves one drawn item by `(dx, dy)`, used by lyric autoplace and by the
    /// user offset of a direction.
    pub fn translate(&mut self, dx: i32, dy: i32) {
        match &mut self.geometry {
            Geometry::Glyph { x, y, .. }
            | Geometry::Path { x, y, .. }
            | Geometry::Text { x, y, .. }
            | Geometry::Scaled { x, y, .. }
            | Geometry::Rotated { x, y, .. }
            | Geometry::Rect { x, y, .. } => {
                *x += dx;
                *y += dy;
            }
            Geometry::Beam { x1, y1, x2, y2, .. } => {
                *x1 += dx;
                *y1 += dy;
                *x2 += dx;
                *y2 += dy;
            }
            Geometry::Line { x1, y1, x2, y2, .. } => {
                *x1 += dx;
                *y1 += dy;
                *x2 += dx;
                *y2 += dy;
            }
            Geometry::Ellipse { x, y, .. } | Geometry::Box { x, y, .. } => {
                *x += dx;
                *y += dy;
            }
            Geometry::Curve(path) => {
                for point in [
                    &mut path.start,
                    &mut path.end,
                    &mut path.c1,
                    &mut path.c2,
                    &mut path.back1,
                    &mut path.back2,
                ] {
                    point.0 += dx;
                    point.1 += dy;
                }
            }
            Geometry::Stroke {
                start, c1, c2, end, ..
            } => {
                for point in [start, c1, c2, end] {
                    point.0 += dx;
                    point.1 += dy;
                }
            }
        }
    }

    /// Moves one drawn item down by `dy`, used by lyric autoplace.
    pub fn translate_y(&mut self, dy: i32) {
        self.translate(0, dy);
    }

    /// Scales one item to a staff's magnitude around its staff's top line.
    ///
    /// // Port of `EngravingItem::mag()` (`engravingitem.cpp:2911-2918`) and
    /// `Staff::staffMag` (`staff.cpp:991-1004`): the staff spatium is the
    /// score spatium times `mag`, so glyph outlines, stems, ledger lines,
    /// lyric text and inter-staff distances all scale. Horizontal segment
    /// positions are shared by every staff of a system and are left alone.
    /// `mag == 1024` is a no-op, so the default output is byte-identical.
    pub fn scale_staff(&mut self, staff_y: i32, mag: i32) {
        if mag == 1024 {
            return;
        }
        let scaled = |value: i32| value * mag / 1024;
        let at = |value: i32| staff_y + scaled(value - staff_y);
        match &mut self.geometry {
            Geometry::Glyph { y, mag: m, .. }
            | Geometry::Path { y, mag: m, .. }
            | Geometry::Rotated { y, mag: m, .. } => {
                *y = at(*y);
                *m = scaled(*m);
            }
            Geometry::Text { y, size, .. } => {
                *y = at(*y);
                *size = scaled(*size);
            }
            Geometry::Rect { y, w, h, .. } => {
                *y = at(*y);
                // A system's staff lines and bar lines span the shared
                // horizontal grid; their width is not a staff-size quantity.
                if self.kind != ItemKind::StaffLine
                    && self.kind != ItemKind::BarLine
                    && self.kind != ItemKind::Bracket
                {
                    *w = scaled(*w);
                }
                *h = scaled(*h);
            }
            Geometry::Beam { y1, y2, width, .. } => {
                *y1 = at(*y1);
                *y2 = at(*y2);
                *width = scaled(*width);
            }
            Geometry::Line { y1, y2, width, .. } => {
                *y1 = at(*y1);
                *y2 = at(*y2);
                *width = scaled(*width);
            }
            Geometry::Ellipse {
                y, w, h, stroke, ..
            } => {
                *y = at(*y);
                *w = scaled(*w);
                *h = scaled(*h);
                *stroke = scaled(*stroke);
            }
            Geometry::Box { y, w, h, .. } => {
                *y = at(*y);
                *w = scaled(*w);
                *h = scaled(*h);
            }
            Geometry::Curve(path) => {
                for point in [
                    &mut path.start,
                    &mut path.end,
                    &mut path.c1,
                    &mut path.c2,
                    &mut path.back1,
                    &mut path.back2,
                ] {
                    point.1 = at(point.1);
                }
                path.stroke = scaled(path.stroke);
            }
            Geometry::Stroke {
                start,
                c1,
                c2,
                end,
                width,
            } => {
                start.1 = at(start.1);
                c1.1 = at(c1.1);
                c2.1 = at(c2.1);
                end.1 = at(end.1);
                *width = scaled(*width);
            }
            // Braces are stretched to the bracket height by `decor`, in
            // absolute staff spaces, and are not part of a staff's ink.
            Geometry::Scaled { .. } => {}
        }
    }

    /// Position of the item's origin in fixed-point staff spaces.
    pub const fn origin(&self) -> (i32, i32) {
        match self.geometry {
            Geometry::Glyph { x, y, .. }
            | Geometry::Path { x, y, .. }
            | Geometry::Text { x, y, .. }
            | Geometry::Scaled { x, y, .. }
            | Geometry::Rotated { x, y, .. } => (x, y),
            Geometry::Rect { x, y, .. }
            | Geometry::Beam { x1: x, y1: y, .. }
            | Geometry::Ellipse { x, y, .. }
            | Geometry::Box { x, y, .. } => (x, y),
            Geometry::Line { x1: x, y1: y, .. } => (x, y),
            Geometry::Curve(path) => path.start,
            Geometry::Stroke { start, .. } => start,
        }
    }

    /// Axis-aligned bounding box in fixed-point staff spaces.
    ///
    /// SMuFL bounding boxes use up-positive y; the display list uses
    /// down-positive y (`tdraw.cpp:2602-2614`), so the glyph's top edge is
    /// `y - bbox[3]`.
    pub fn bbox(&self, list: &DisplayList) -> Option<(i32, i32, i32, i32)> {
        match self.geometry {
            Geometry::Rect { x, y, w, h } | Geometry::Box { x, y, w, h } => {
                Some((x, y, x + w, y + h))
            }
            Geometry::Ellipse { x, y, w, h, stroke } => {
                let half = stroke.max(0) / 2;
                Some((x - half, y - half, x + w + half, y + h + half))
            }
            Geometry::Line {
                x1,
                y1,
                x2,
                y2,
                width,
                round_cap,
            } => {
                let half = width / 2;
                let grows = if round_cap { half } else { 0 };
                Some((
                    x1.min(x2) - half - grows,
                    y1.min(y2) - half - grows,
                    x1.max(x2) + half + grows,
                    y1.max(y2) + half + grows,
                ))
            }
            Geometry::Curve(path) => Some(path.bbox()),
            Geometry::Stroke {
                start,
                c1,
                c2,
                end,
                width,
            } => {
                // The cubic lies inside the convex hull of its four points.
                let xs = [start.0, c1.0, c2.0, end.0];
                let ys = [start.1, c1.1, c2.1, end.1];
                let left = xs.into_iter().min()?;
                let right = xs.into_iter().max()?;
                let top = ys.into_iter().min()?;
                let bottom = ys.into_iter().max()?;
                if self.kind == ItemKind::StemSlash {
                    // `TLayout::layoutStemSlash` (`tlayout.cpp:5281-5283`):
                    // `normalized().adjusted(-w / 2, -w / 2, w, w)`.
                    Some((
                        left - width / 2,
                        top - width / 2,
                        right + width,
                        bottom + width,
                    ))
                } else {
                    Some((left, top, right, bottom))
                }
            }
            Geometry::Beam {
                x1,
                y1,
                x2,
                y2,
                width,
            } => Some((x1.min(x2), y1.min(y2), x1.max(x2), y1.max(y2) + width)),
            Geometry::Glyph { x, y, mag, .. } | Geometry::Path { x, y, mag, .. } => {
                let g = list.glyph_name(self).and_then(scoretk_smufl::glyph)?;
                let b = g.bbox;
                let scaled = |units: i16| units_to_fixed(units) * mag / 1024;
                Some((
                    x + scaled(b[0]),
                    y - scaled(b[3]),
                    x + scaled(b[2]),
                    y - scaled(b[1]),
                ))
            }
            Geometry::Rotated {
                x,
                y,
                mag,
                cos,
                sin,
                ..
            } => {
                let g = list.glyph_name(self).and_then(scoretk_smufl::glyph)?;
                let [left, bottom, right, top] =
                    g.bbox.map(|units| units_to_fixed(units) * mag / 1024);
                let corners = [
                    (left, -top),
                    (right, -top),
                    (left, -bottom),
                    (right, -bottom),
                ]
                .map(|corner| rotate(corner, cos, sin));
                let xs = corners.map(|c| c.0);
                let ys = corners.map(|c| c.1);
                Some((
                    x + xs.into_iter().min()?,
                    y + ys.into_iter().min()?,
                    x + xs.into_iter().max()?,
                    y + ys.into_iter().max()?,
                ))
            }
            Geometry::Scaled {
                glyph,
                x,
                y,
                sx,
                sy,
            } => {
                let g = GLYPHS.get(usize::from(glyph))?;
                let b = g.bbox;
                // `sx`/`sy` scale fixed-point staff spaces (1/1024 sp), so the
                // font units must go through `units_to_fixed` first; applying
                // them to raw units made the box 4.096× too small (the brace
                // covered a quarter of its group).
                let left = x + units_to_fixed(b[0]) * sx / 1024;
                let right = x + units_to_fixed(b[2]) * sx / 1024;
                // SMuFL y is up-positive: the translated outline's lowest
                // point is `y - b[1] * sy`.
                Some((
                    left,
                    y - units_to_fixed(b[3]) * sy / 1024,
                    right,
                    y - units_to_fixed(b[1]) * sy / 1024,
                ))
            }
            Geometry::Text {
                codepoint,
                x,
                y,
                size,
                bold,
                italic,
            } => {
                let g = scoretk_smufl::text_glyph(codepoint, bold, italic)?;
                let scale = |units: i16| i32::from(units) * size / i32::from(scoretk_smufl::UPEM);
                Some((
                    x + scale(g.bbox[0]),
                    y - scale(g.bbox[3]),
                    x + scale(g.bbox[2]),
                    y - scale(g.bbox[1]),
                ))
            }
        }
    }
}

/// The display list of one page; allocated in the caller's arena by the host
/// (the page cache of plan §4b is not part of this crate).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DisplayList {
    pub page: usize,
    pub items: Vec<DisplayItem>,
    /// Compact table of textual source ranges, interned by `set_note` and
    /// de-duplicated: only GABC notes carry one. The string identifier is
    /// derived from it at serialisation time.
    pub sources: Vec<NoteSourceRange>,
    /// Placement inherited by the next pushed items.
    context: SourceRef,
    /// Note identity inherited by the next pushed note-level items.
    current_note: Option<NoteIdentity>,
}

impl DisplayList {
    pub fn new(page: usize) -> Self {
        Self {
            page,
            items: Vec::new(),
            sources: Vec::new(),
            context: SourceRef::none(),
            current_note: None,
        }
    }

    /// Stamps an item with the current placement and note identity. All
    /// geometry stays byte-identical: only the two packed words change.
    pub fn push(&mut self, mut item: DisplayItem) {
        let mut source = self.context;
        if let Some(note) = &self.current_note {
            source.set_note(note, &mut self.sources);
        }
        item.source = source;
        self.items.push(item);
    }

    /// Items with no measure (title, system decorations).
    pub fn set_system(&mut self, system: usize) {
        self.context = SourceRef::system(system);
        self.current_note = None;
    }

    /// Items of one staff in the current system.
    pub fn set_staff(&mut self, system: usize, staff: usize, part: usize) {
        self.context = SourceRef::staff_placement(system, staff, part);
        self.current_note = None;
    }

    /// Items of one displayed measure; `measure` is the 0-based ordinal of
    /// `Score::measures`, i.e. `timeline.measures[].ordinal`.
    pub fn set_measure(&mut self, measure: usize, part: usize) {
        self.context = self.context.with_measure(measure, part);
    }

    /// Note identity of the next note-level items; `None` clears it.
    pub fn set_note(&mut self, note: Option<NoteIdentity>) {
        self.current_note = note;
    }

    /// Adds a glyph by SMuFL name; unknown names are ignored (the generated
    /// subset covers the notation families the engraver emits).
    pub fn glyph(&mut self, kind: ItemKind, name: &str, x: i32, y: i32) {
        if let Some(index) = scoretk_smufl::glyph_index(name) {
            self.push(DisplayItem::glyph(kind, index, x, y));
        }
    }

    /// Adds the quadratic outline of a glyph by SMuFL name.
    pub fn path(&mut self, kind: ItemKind, name: &str, x: i32, y: i32) {
        if let Some(index) = scoretk_smufl::glyph_index(name) {
            self.push(DisplayItem::path(kind, index, x, y));
        }
    }

    /// Applies a staff magnitude to the items emitted for one staff. The
    /// caller passes the half-open index range of that staff's items, so
    /// system decorations and other staves are untouched.
    pub fn scale_staff_range(&mut self, start: usize, end: usize, staff_y: i32, mag: i32) {
        if mag == 1024 {
            return;
        }
        for item in &mut self.items[start..end] {
            item.scale_staff(staff_y, mag);
        }
    }

    /// Number of items of a given kind, used by the oracle and tests.
    pub fn count(&self, kind: ItemKind) -> usize {
        self.items.iter().filter(|item| item.kind == kind).count()
    }

    /// Name of the SMuFL glyph referenced by an item, if any.
    pub fn glyph_name(&self, item: &DisplayItem) -> Option<&'static str> {
        match item.geometry {
            Geometry::Glyph { glyph, .. }
            | Geometry::Path { glyph, .. }
            | Geometry::Rotated { glyph, .. } => GLYPHS.get(usize::from(glyph)).map(|g| g.name),
            Geometry::Rect { .. }
            | Geometry::Beam { .. }
            | Geometry::Text { .. }
            | Geometry::Scaled { .. }
            | Geometry::Curve(_)
            | Geometry::Stroke { .. }
            | Geometry::Line { .. }
            | Geometry::Ellipse { .. }
            | Geometry::Box { .. } => None,
        }
    }
}
