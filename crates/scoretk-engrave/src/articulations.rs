// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/chordlayout.cpp`
// (`layoutArticulations`, `layoutArticulations2`),
// `src/engraving/rendering/score/autoplace.cpp`
// (`autoplaceSegmentElement`), `slurtielayout.cpp` (`fixArticulations`),
// `chordlayout.cpp` (`layoutArticulations3`) and
// `src/engraving/dom/articulation.cpp` of
// MuseScore Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and
// others, modified (rewritten in Rust) in 2026.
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

//! Chord articulations and ornaments (an ornament is an articulation in
//! MuseScore: one stack, `Chord::articulations()`).
//!
//! Positions are computed in the staff's own unscaled coordinates (y = 0 on
//! the top line, like the rest of the page pass before `scale_staff_range`);
//! x offsets are relative to the chord's x and already follow the magnitude.
//! A sign's position is its glyph origin, as `EngravingItem::pos()`.

use alloc::vec::Vec;

use scoretk_core::model::{
    Articulation, ArticulationAnchor, ArticulationType, Ornament, Placement,
};
use scoretk_smufl::{glyph, glyph_index, units_to_fixed};

use crate::atoms::{has_stem, Atom, MeasureAtom};
use crate::curves::{CurveKind, PlacedSlur};
use crate::display::{CurvePath, DisplayItem, DisplayList, Geometry, ItemKind};
use crate::grace::{intrinsic_mag, scaled};
use crate::ornaments::{self, SignAccidental};
use crate::strokes::Strokes;
use crate::style::{HALF_SP, SP};

/// `propertyDistanceHead`/`propertyDistanceStem` 0.4 sp
/// (`styledef.cpp:267-268`).
const HEAD_DISTANCE: i32 = SP * 4 / 10;
const STEM_DISTANCE: i32 = SP * 4 / 10;
/// `articulationMinDistance` 0.4 sp (`styledef.cpp:1960`).
const MIN_DISTANCE: i32 = SP * 4 / 10;
/// Extra room left for a tie (`layoutArticulations`,
/// `chordlayout.cpp:781-800`).
const TENUTO_TIE_DISTANCE: i32 = SP * 6 / 10;
const STACCATO_TIE_DISTANCE: i32 = SP * 4 / 10;

/// The kern of an accent on the staccato under or over it, outside the staff
/// (`layoutArticulations2`, `chordlayout.cpp:1019`).
const STACCATO_ACCENT_KERN: i32 = SP * 2 / 10;

/// A box, `(left, top, right, bottom)`.
type Box4 = (i32, i32, i32, i32);

/// The symbol of an articulation (`SymId` without its `Above`/`Below`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Symbol {
    Staccato,
    Staccatissimo,
    Accent,
    Marcato,
    Tenuto,
    Stress,
    Unstress,
    AccentStaccato,
    TenutoAccent,
    TenutoStaccato,
    MarcatoStaccato,
    MarcatoTenuto,
    UpBow,
    DownBow,
    Harmonic,
    Open,
    Stopped,
    SnapPizzicato,
    /// An ornament, by the name of its glyph (`ornaments::glyph_name`).
    Ornament(&'static str),
}

impl Symbol {
    fn of(kind: &ArticulationType) -> Option<Self> {
        use ArticulationType as T;
        Some(match kind {
            T::Staccato => Self::Staccato,
            T::Staccatissimo => Self::Staccatissimo,
            T::Accent => Self::Accent,
            T::Marcato => Self::Marcato,
            T::Tenuto => Self::Tenuto,
            T::Portato => Self::TenutoStaccato,
            T::Stress => Self::Stress,
            T::Unstress => Self::Unstress,
            T::UpBow => Self::UpBow,
            T::DownBow => Self::DownBow,
            T::Harmonic => Self::Harmonic,
            T::Open => Self::Open,
            T::Stopped => Self::Stopped,
            T::SnapPizzicato => Self::SnapPizzicato,
            // Leland has no soft accent nor staccatissimo stroke; fermatas
            // and breaths are not drawn from the chord's list.
            _ => return None,
        })
    }

    /// `splitArticulations` backwards: the pivot model keeps the two halves of
    /// a combined symbol (`articAccentStaccato`…), which MuseScore 4.1+
    /// draws as one glyph.
    fn join(first: Self, second: Self) -> Option<Self> {
        Some(match (first, second) {
            (Self::Staccato, Self::Accent) => Self::AccentStaccato,
            (Self::Tenuto, Self::Accent) => Self::TenutoAccent,
            (Self::Staccato, Self::Tenuto) => Self::TenutoStaccato,
            (Self::Staccato, Self::Marcato) => Self::MarcatoStaccato,
            (Self::Tenuto, Self::Marcato) => Self::MarcatoTenuto,
            _ => return None,
        })
    }

    /// The glyph on the given side (`Articulation::setUp`,
    /// `articulation.cpp:136-160`).
    fn glyph(self, up: bool) -> &'static str {
        macro_rules! side {
            ($name:literal) => {
                if up {
                    concat!($name, "Above")
                } else {
                    concat!($name, "Below")
                }
            };
        }
        match self {
            Self::Staccato => side!("articStaccato"),
            Self::Staccatissimo => side!("articStaccatissimo"),
            Self::Accent => side!("articAccent"),
            Self::Marcato => side!("articMarcato"),
            Self::Tenuto => side!("articTenuto"),
            Self::Stress => side!("articStress"),
            Self::Unstress => side!("articUnstress"),
            Self::AccentStaccato => side!("articAccentStaccato"),
            Self::TenutoAccent => side!("articTenutoAccent"),
            Self::TenutoStaccato => side!("articTenutoStaccato"),
            Self::MarcatoStaccato => side!("articMarcatoStaccato"),
            Self::MarcatoTenuto => side!("articMarcatoTenuto"),
            Self::UpBow if up => "stringsUpBow",
            Self::UpBow => "stringsUpBowTurned",
            Self::DownBow if up => "stringsDownBow",
            Self::DownBow => "stringsDownBowTurned",
            Self::Harmonic => "stringsHarmonic",
            Self::Open => "brassMuteOpen",
            Self::Stopped => "brassMuteClosed",
            Self::SnapPizzicato => side!("pluckedSnapPizzicato"),
            // No ornament of Leland has a `Turned` or `Below` variant.
            Self::Ornament(name) => name,
        }
    }

    /// `Articulation::layoutCloseToNote` (`articulation.cpp:264-272`): a
    /// single staccato or tenuto.
    fn close_to_note(self) -> bool {
        matches!(self, Self::Staccato | Self::Tenuto)
    }

    /// `Articulation::isBasicArticulation` (`articulation.cpp:617-637`).
    fn basic(self) -> bool {
        !matches!(
            self,
            Self::Unstress
                | Self::UpBow
                | Self::DownBow
                | Self::Harmonic
                | Self::Open
                | Self::Stopped
                | Self::SnapPizzicato
                | Self::Ornament(_)
        )
    }

    /// `Articulation::isStaccato`, combined signs included.
    fn staccato(self) -> bool {
        matches!(
            self,
            Self::Staccato | Self::AccentStaccato | Self::TenutoStaccato | Self::MarcatoStaccato
        )
    }

    /// `Articulation::isAccent`.
    fn accent(self) -> bool {
        matches!(self, Self::Accent | Self::AccentStaccato)
    }

    /// `AnchorGroup::OTHER` (`articulation.cpp:357-422`), anchored by
    /// `articulationAnchorOther` = TOP (`styledef.cpp:275`).
    fn other_group(self) -> bool {
        matches!(
            self,
            Self::UpBow
                | Self::DownBow
                | Self::Harmonic
                | Self::Open
                | Self::Stopped
                | Self::SnapPizzicato
        )
    }

    /// `articMarcatoAbove..articMarcatoTenutoBelow`.
    fn marcato(self) -> bool {
        matches!(
            self,
            Self::Marcato | Self::MarcatoStaccato | Self::MarcatoTenuto
        )
    }
}

/// Whether the engraving draws this articulation (`omitted.rs`).
pub(crate) fn draws(kind: &ArticulationType) -> bool {
    Symbol::of(kind).is_some()
}

/// One articulation of a chord as the source gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Source {
    symbol: Symbol,
    anchor: ArticulationAnchor,
    up: bool,
    /// Accidentals of an ornament, `[above, below]`.
    accidentals: [Option<&'static str>; 2],
}

/// The visible signs of a chord, the split halves joined back, then the
/// ornaments: the pivot model keeps the two lists apart, so the order between
/// an articulation and an ornament of the file is lost.
fn sources(articulations: &[Articulation], ornaments: &[Ornament]) -> Vec<Source> {
    let mut list: Vec<Source> = Vec::new();
    // Whether the previous articulation of the chord is the last sign.
    let mut previous_listed = false;
    for articulation in articulations {
        let Some(symbol) = Symbol::of(&articulation.kind).filter(|_| articulation.visible) else {
            previous_listed = false;
            continue;
        };
        if articulation.joined && previous_listed {
            if let Some(last) = list.last_mut() {
                if let Some(joined) = Symbol::join(last.symbol, symbol) {
                    last.symbol = joined;
                    previous_listed = false;
                    continue;
                }
            }
        }
        list.push(Source {
            symbol,
            anchor: articulation.anchor,
            up: articulation.up,
            accidentals: [None; 2],
        });
        previous_listed = true;
    }
    for ornament in ornaments.iter().filter(|o| o.visible) {
        let Some(name) = ornaments::glyph_name(&ornament.kind) else {
            continue;
        };
        list.push(Source {
            symbol: Symbol::Ornament(name),
            anchor: match ornament.placement {
                Some(Placement::Above) => ArticulationAnchor::Up,
                Some(Placement::Below) => ArticulationAnchor::Down,
                None => ArticulationAnchor::Auto,
            },
            up: ornament.placement != Some(Placement::Below),
            accidentals: ornaments::accidental_names(ornament),
        });
    }
    list
}

/// One notehead of the chord.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Head {
    pub(crate) line: i32,
    /// Left edge, relative to the chord's x.
    pub(crate) x: i32,
    pub(crate) width: i32,
    pub(crate) height: i32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Stem {
    pub(crate) width: i32,
    /// The free end of the stem.
    pub(crate) tip: i32,
    /// Top and bottom of the flag at that end.
    pub(crate) hook: Option<(i32, i32)>,
}

impl Stem {
    /// The end of the chord on the stem side: the flag sticks out of the
    /// stem.
    fn end(&self, up: bool) -> i32 {
        match self.hook {
            Some((top, _)) if up => top,
            Some((_, bottom)) => bottom,
            None => self.tip,
        }
    }
}

/// What the layout of one chord's articulations reads.
#[derive(Clone, Debug)]
pub(crate) struct Chord {
    /// Top head first.
    pub(crate) heads: Vec<Head>,
    pub(crate) up: bool,
    pub(crate) stem: Option<Stem>,
    pub(crate) beamed: bool,
    /// `Measure::hasVoices` over the chord's duration.
    pub(crate) has_voices: bool,
    /// A tie leaves room above / below (`leaveSpaceForTie`).
    pub(crate) tie_above: bool,
    pub(crate) tie_below: bool,
    /// Staff lines.
    pub(crate) lines: i32,
    /// `Chord::intrinsicMag`.
    pub(crate) own: i32,
    /// Second or fourth voice.
    pub(crate) odd_voice: bool,
}

impl Chord {
    pub(crate) fn up_head(&self) -> Head {
        self.heads[0]
    }

    pub(crate) fn down_head(&self) -> Head {
        self.heads[self.heads.len() - 1]
    }

    /// `ChordLayout::centerX` (`chordlayout.cpp:2450-2461`).
    fn center_x(&self) -> i32 {
        let head = if self.up {
            self.down_head()
        } else {
            self.up_head()
        };
        head.x + head.width / 2
    }

    /// The stem-side x of `ArticulationStemSideAlign::AVERAGE`.
    fn stem_side_x(&self) -> i32 {
        let Some(stem) = self.stem else {
            return self.center_x();
        };
        let down = self.down_head();
        if self.up {
            down.x + down.width - (stem.width / 2 + down.width / 2) / 2
        } else {
            (stem.width / 2 + self.center_x()) / 2
        }
    }
}

/// One placed sign.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sign {
    symbol: Symbol,
    up: bool,
    /// Glyph origin.
    x: i32,
    y: i32,
    /// Glyph box around the origin.
    width: i32,
    top: i32,
    bottom: i32,
    /// Accidentals of an ornament.
    accidentals: [Option<SignAccidental>; 2],
}

impl Sign {
    fn new(symbol: Symbol, up: bool, own: i32) -> Self {
        let bbox = glyph(symbol.glyph(up)).map_or([0; 4], |g| g.bbox);
        let at = |value| scaled(units_to_fixed(value), own);
        Self {
            symbol,
            up,
            x: 0,
            y: 0,
            width: at(bbox[2] - bbox[0]),
            top: -at(bbox[3]),
            bottom: -at(bbox[1]),
            accidentals: [None; 2],
        }
    }

    fn height(&self) -> i32 {
        self.bottom - self.top
    }

    /// The boxes of the sign's shape (`TLayout::fillArticulationShape`,
    /// `tlayout.cpp:919-985`): an accent is a wedge, three boxes growing
    /// towards its tip; an ornament has its accidentals
    /// (`TLayout::layoutOrnament`), which `height` leaves out
    /// (`EngravingItem::LayoutData::bbox`, `engravingitem.cpp:2779-2782`).
    fn shape(&self) -> Vec<Box4> {
        let (x, width, height) = (self.x, self.width, self.height());
        if self.symbol != Symbol::Accent {
            let mut boxes = alloc::vec![(x, self.y + self.top, x + width, self.y + self.bottom)];
            boxes.extend(self.accidentals.iter().flatten().map(|a| {
                let (x0, y0, x1, y1) = a.ink;
                (x + x0, self.y + y0, x + x1, self.y + y1)
            }));
            return boxes;
        }
        let (w3, h3) = (width / 3, height / 3);
        let y = self.y - if self.up { height } else { 0 };
        alloc::vec![
            (x, y, x + w3, y + height),
            (x + w3, y + h3, x + 2 * w3, y + 2 * h3),
            (x + 2 * w3, y + h3 * 5 / 4, x + width, y + h3 * 7 / 4),
        ]
    }
}

/// Direction of one sign (`layoutArticulations`, `chordlayout.cpp:825-842`).
fn direction(chord: &Chord, source: Source) -> bool {
    match source.anchor {
        ArticulationAnchor::Up => true,
        ArticulationAnchor::Down => false,
        ArticulationAnchor::Auto if source.symbol.other_group() => true,
        ArticulationAnchor::Auto if chord.has_voices => chord.up,
        ArticulationAnchor::Auto if matches!(source.symbol, Symbol::Ornament(_)) => {
            !chord.odd_voice
        }
        ArticulationAnchor::Auto => source.symbol.marcato() || !chord.up,
    }
}

/// `std::round(value / unit)`.
fn round_div(value: i32, unit: i32) -> i32 {
    if value >= 0 {
        (value + unit / 2) / unit
    } else {
        -((-value + unit / 2) / unit)
    }
}

/// The signs of a chord, and the staccato and tenuto placed next to the head
/// or the stem. The other ones are only given their direction.
///
/// // Port of `ChordLayout::layoutArticulations`
/// // (`chordlayout.cpp:781-1010`).
fn layout_close(chord: &Chord, sources: &[Source]) -> Vec<Sign> {
    let num_close = sources.iter().filter(|s| s.symbol.close_to_note()).count() as i32;
    let staff_up = sources.iter().any(|s| !s.symbol.close_to_note() && s.up);
    let staff_down = sources.iter().any(|s| !s.symbol.close_to_note() && !s.up);
    // `_lineDist` is half a space: y is counted in staff positions.
    let lines = (chord.lines - 1) * 2;
    let mut signs = Vec::new();
    let mut previous: Option<(bool, i32)> = None;
    for &source in sources {
        let up = direction(chord, source);
        let mut sign = Sign::new(source.symbol, up, chord.own);
        sign.accidentals = ornaments::place_accidentals(
            source.accidentals,
            (sign.width, sign.top, sign.bottom),
            chord.own,
        );
        if !source.symbol.close_to_note() {
            signs.push(sign);
            continue;
        }
        let tie = if up { chord.tie_above } else { chord.tie_below };
        let tie_distance = if source.symbol == Symbol::Staccato {
            STACCATO_TIE_DISTANCE
        } else {
            TENUTO_TIE_DISTANCE
        };
        let head_side = up != chord.up;
        let height = sign.height();
        let adjust = if up { staff_up } else { staff_down };
        let mut x = if (!head_side || !source.symbol.basic()) && chord.stem.is_some() {
            chord.stem_side_x()
        } else {
            chord.center_x()
        };
        let mut y;
        if !up {
            if let Some(stem) = chord.stem.filter(|_| !head_side) {
                y = stem.end(false);
                let mut line = round_div(y + HALF_SP, HALF_SP);
                if line < lines && line % 2 == 0 {
                    line += 1;
                }
                let distance = line * HALF_SP - stem.tip;
                if line < lines && chord.beamed && distance < STEM_DISTANCE {
                    line = (line + 2).min(lines);
                }
                if line < lines {
                    y = line * HALF_SP - height / 2;
                } else if line == lines {
                    y = STEM_DISTANCE + lines * HALF_SP;
                } else {
                    y += STEM_DISTANCE;
                }
            } else {
                let down = chord.down_head();
                let mut line = down.line.max(-1);
                if adjust && num_close > 0 {
                    line = line.max(lines - (1 + num_close * 2));
                }
                if line < lines - 1 {
                    if tie && line % 2 != 0 {
                        line += 1;
                    }
                    y = ((line & !1) + 3) * HALF_SP - height / 2;
                } else {
                    y = down.line * HALF_SP + down.height / 2 + HEAD_DISTANCE;
                    if tie {
                        y += tie_distance;
                    }
                }
            }
            if let Some((_, previous_height)) = previous.filter(|p| p.0 == up) {
                let staff_bottom = (chord.lines - 2) * 2;
                if (head_side && chord.down_head().line < staff_bottom)
                    || (!head_side && y < (staff_bottom + 1) * HALF_SP)
                {
                    y += SP;
                } else {
                    y += previous_height + MIN_DISTANCE;
                }
            }
        } else {
            if let Some(stem) = chord.stem.filter(|_| !head_side) {
                y = stem.end(true);
                let mut line = round_div(y - HALF_SP, HALF_SP);
                if line > 0 && line % 2 == 0 {
                    line -= 1;
                }
                let distance = stem.tip - line * HALF_SP;
                if line > 0 && chord.beamed && distance < STEM_DISTANCE {
                    line = (line - 2).max(0);
                }
                if line > 0 {
                    y = line * HALF_SP + height / 2;
                } else if line == 0 {
                    y = -STEM_DISTANCE;
                } else {
                    y -= STEM_DISTANCE;
                }
            } else {
                x = chord.center_x();
                let top = chord.up_head();
                let mut line = top.line.min(lines + 1);
                if adjust && num_close > 0 {
                    line = line.min(1 + num_close * 2);
                }
                if line > 1 {
                    if tie && line % 2 != 0 {
                        line -= 1;
                    }
                    y = (((line + 1) & !1) - 3) * HALF_SP + height / 2;
                } else {
                    y = top.line * HALF_SP - chord.down_head().height / 2 - HEAD_DISTANCE;
                    if tie {
                        y -= tie_distance;
                    }
                }
            }
            if let Some((_, previous_height)) = previous.filter(|p| p.0 == up) {
                if (head_side && chord.up_head().line > 2) || (!head_side && y > 0) {
                    y -= SP;
                } else {
                    y -= previous_height + MIN_DISTANCE;
                }
            }
        }
        sign.x = x - sign.width / 2;
        sign.y = y;
        previous = Some((up, height));
        signs.push(sign);
    }
    signs
}

/// Places every sign that does not sit next to the note outside the staff,
/// after the close ones.
///
/// // Port of `ChordLayout::layoutArticulations2`
/// // (`chordlayout.cpp:1019-1176`).
fn layout_outer(chord: &Chord, signs: &mut [Sign]) {
    let head_x = chord.center_x();
    let stem_x = chord.stem_side_x();
    let scale = |distance| scaled(distance, chord.own);
    let staff_height = (chord.lines - 1) * SP;
    let half_head = chord.up_head().height / 2;
    let mut chord_top = chord.up_head().line * HALF_SP - half_head;
    let mut chord_bottom = chord.down_head().line * HALF_SP + half_head;
    let mut staff_top = -scale(HEAD_DISTANCE);
    let mut staff_bottom = staff_height + scale(HEAD_DISTANCE);
    if let Some(stem) = chord.stem {
        if chord.up {
            chord_top = stem.end(true);
        } else {
            chord_bottom = stem.end(false);
        }
    }
    chord_top -= scale(if chord.up {
        STEM_DISTANCE
    } else {
        HEAD_DISTANCE
    });
    chord_bottom += scale(if chord.up {
        HEAD_DISTANCE
    } else {
        STEM_DISTANCE
    });
    for sign in signs.iter().filter(|sign| sign.symbol.close_to_note()) {
        if sign.up {
            chord_top = sign.y - sign.height() - scale(MIN_DISTANCE);
        } else {
            chord_bottom = sign.y + sign.height() + scale(MIN_DISTANCE);
        }
    }
    staff_top = staff_top.min(chord_top);
    staff_bottom = staff_bottom.max(chord_bottom);

    let mut staccato: Option<(bool, i32)> = None;
    for sign in signs.iter_mut() {
        let mut kern = 0;
        if sign.symbol.staccato() {
            staccato = Some((sign.up, sign.y));
        } else {
            if staccato.is_some_and(|(up, y)| {
                sign.symbol.accent() && up == sign.up && (y <= 0 || y >= staff_height)
            }) {
                kern = STACCATO_ACCENT_KERN;
            }
            staccato = None;
        }
        if sign.symbol.close_to_note() {
            continue;
        }
        // Above: `!chord->up() || !isBasicArticulation() ? headSideX :
        // stemSideX`; below the mirror image.
        let x = if chord.up == sign.up && sign.symbol.basic() {
            stem_x
        } else {
            head_x
        };
        sign.x = x - sign.width / 2;
        if sign.up {
            sign.y = staff_top + kern;
            staff_top = sign.y - sign.height() - scale(MIN_DISTANCE);
        } else {
            sign.y = staff_bottom - kern;
            staff_bottom = sign.y + sign.height() + scale(MIN_DISTANCE);
        }
    }
}

/// Moves a sign away from what already occupies its side.
///
/// // Port of `Autoplace::autoplaceSegmentElement` (`autoplace.cpp:39-120`)
/// // with `articulationMinDistance` and no horizontal clearance.
fn autoplace(sign: &mut Sign, obstacles: &[Box4]) {
    let mut overlap = i32::MIN;
    for (x0, y0, x1, y1) in sign.shape() {
        for &(left, top, right, bottom) in obstacles {
            if x0 < right && left < x1 {
                overlap = overlap.max(if sign.up { y1 - top } else { bottom - y0 });
            }
        }
    }
    if overlap > -MIN_DISTANCE {
        let shift = overlap + MIN_DISTANCE;
        sign.y += if sign.up { -shift } else { shift };
    }
}

/// The boxes of one item between `left` and `right`, relative to the staff:
/// slanted beams and curves are cut in slices.
pub(crate) fn item_boxes(
    item: &DisplayItem,
    list: &DisplayList,
    staff_y: i32,
    (left, right): (i32, i32),
    boxes: &mut Vec<Box4>,
) {
    let Some((x0, y0, x1, y1)) = item.bbox(list) else {
        return;
    };
    if x1 <= left || right <= x0 {
        return;
    }
    match item.geometry {
        Geometry::Beam {
            x1: from,
            y1: from_y,
            x2: to,
            y2: to_y,
            width,
        } if to != from => {
            let at = |x: i32| from_y + (to_y - from_y) * (x - from) / (to - from);
            let (a, b) = (left.max(x0), right.min(x1));
            boxes.push((
                a,
                at(a).min(at(b)) - staff_y,
                b,
                at(a).max(at(b)) + width - staff_y,
            ));
        }
        Geometry::Curve(path) => curve_boxes(path, staff_y, boxes),
        _ => boxes.push((x0, y0 - staff_y, x1, y1 - staff_y)),
    }
}

/// Slices of a filled curve.
fn curve_boxes(path: CurvePath, staff_y: i32, boxes: &mut Vec<Box4>) {
    const SLICES: i64 = 16;
    let point = |c1: (i32, i32), c2: (i32, i32), step: i64| {
        let (t, u) = (step, SLICES - step);
        let weights = [u * u * u, 3 * u * u * t, 3 * u * t * t, t * t * t];
        let mix = |values: [i32; 4]| {
            let sum: i64 = values
                .iter()
                .zip(weights)
                .map(|(&v, w)| i64::from(v) * w)
                .sum();
            (sum / (SLICES * SLICES * SLICES)) as i32
        };
        (
            mix([path.start.0, c1.0, c2.0, path.end.0]),
            mix([path.start.1, c1.1, c2.1, path.end.1]),
        )
    };
    for step in 0..SLICES {
        let points = [
            point(path.c1, path.c2, step),
            point(path.c1, path.c2, step + 1),
            point(path.back1, path.back2, step),
            point(path.back1, path.back2, step + 1),
        ];
        let xs = points.map(|p| p.0);
        let ys = points.map(|p| p.1 - staff_y);
        boxes.push((
            xs.into_iter().min().unwrap_or(0),
            ys.into_iter().min().unwrap_or(0),
            xs.into_iter().max().unwrap_or(0),
            ys.into_iter().max().unwrap_or(0),
        ));
    }
}

/// The signs of one event, for the slurs that end on it or pass over it.
/// Coordinates are those of the display list.
#[derive(Clone, Debug, Default)]
pub(crate) struct EventSigns {
    chord_up: bool,
    signs: Vec<PlacedSign>,
}

#[derive(Clone, Debug)]
struct PlacedSign {
    /// First display item and their number (an ornament has its accidentals).
    item: usize,
    items: usize,
    close: bool,
    up: bool,
    /// Horizontal centre, origin and height (`x() + width() / 2`, `y()`,
    /// `height()`).
    center: i32,
    y: i32,
    height: i32,
    boxes: Vec<Box4>,
}

impl EventSigns {
    pub(crate) fn boxes(&self) -> impl Iterator<Item = Box4> + '_ {
        self.signs
            .iter()
            .flat_map(|sign| sign.boxes.iter().copied())
    }

    /// The display-list item ranges of the placed signs of this event.
    pub(crate) fn item_ranges(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.signs
            .iter()
            .map(|sign| (sign.item, sign.item + sign.items))
    }

    /// `SlurTieLayout::hasArticulationAbove` (`slurtielayout.cpp:1364-1385`)
    /// for the drawn signs: an articulation not close to the note, or an
    /// ornament, on the slur's side.
    pub(crate) fn has_articulation_above(&self, slur_up: bool) -> bool {
        self.signs
            .iter()
            .any(|sign| !sign.close && sign.up == slur_up)
    }

    /// Moves a slur end past the signs next to the note on the slur's side of
    /// the chord.
    ///
    /// // Port of `SlurTieLayout::fixArticulations`
    /// // (`slurtielayout.cpp:852-890`); `inset` is `slurTipInwardAdjust`,
    /// // signed by the end.
    pub(crate) fn anchor(&self, slur_up: bool, inset: i32, x: &mut i32, y: &mut i32) {
        let stem_side = self.chord_up == slur_up;
        let direction = if slur_up { -1 } else { 1 };
        for sign in &self.signs {
            if !sign.close || (sign.up == self.chord_up) != stem_side {
                continue;
            }
            *x = sign.center + inset;
            let limit = sign.y + direction * (sign.height / 2 + HALF_SP);
            *y = if sign.up {
                (*y).min(limit)
            } else {
                (*y).max(limit)
            };
        }
    }
}

/// How far the signs of a chord end have to move for a slur: negative is up.
/// `None` when they are clear of it.
///
/// // Port of the distance of `ChordLayout::layoutArticulations3`
/// // (`chordlayout.cpp:1184-1240`).
fn slur_shift(boxes: &[Box4], sign_up: bool, slur: &[Box4], slur_up: bool) -> Option<i32> {
    let mut clearance = i32::MAX;
    let mut overlap = 0;
    for &(x0, y0, x1, y1) in boxes {
        for &(left, top, right, bottom) in slur {
            if x0 >= right || left >= x1 {
                continue;
            }
            clearance = clearance.min(if sign_up { top - y1 } else { y0 - bottom });
            overlap = overlap.max(if slur_up { y1 - top } else { bottom - y0 });
        }
    }
    (clearance < MIN_DISTANCE).then(|| {
        let distance = MIN_DISTANCE + overlap;
        if slur_up {
            -distance
        } else {
            distance
        }
    })
}

/// Moves the outer signs of a slur's end chords away from it, each one
/// carrying the signs listed after it.
pub(crate) fn clear_slurs(out: &mut DisplayList, signs: &[EventSigns], slurs: &[PlacedSlur]) {
    let mut signs = signs.to_vec();
    for slur in slurs {
        let Geometry::Curve(path) = out.items[slur.item].geometry else {
            continue;
        };
        let mut curve = Vec::new();
        curve_boxes(path, 0, &mut curve);
        for index in [slur.start, slur.end].into_iter().flatten() {
            let Some(event) = signs.get_mut(index) else {
                continue;
            };
            for first in 0..event.signs.len() {
                let sign = &event.signs[first];
                if sign.close {
                    continue;
                }
                let Some(shift) = slur_shift(&sign.boxes, sign.up, &curve, slur.up) else {
                    continue;
                };
                for sign in &mut event.signs[first..] {
                    for item in &mut out.items[sign.item..sign.item + sign.items] {
                        item.translate_y(shift);
                    }
                    sign.y += shift;
                    for b in &mut sign.boxes {
                        b.1 += shift;
                        b.3 += shift;
                    }
                }
            }
        }
    }
}

/// What the page pass knows of one staff on one system.
pub(crate) struct StaffContext<'a> {
    /// The system's measure atoms of the staff.
    pub atoms: &'a [MeasureAtom],
    /// Placed events, with their absolute x.
    pub events: &'a [(i32, &'a Atom)],
    pub stems: &'a [Option<(bool, i32)>],
    pub beam_ends: &'a [Option<(bool, bool)>],
    pub y: i32,
    pub lines: i32,
    pub mag: i32,
    pub part: usize,
    /// First item of the staff in the display list.
    pub staff_start: usize,
    /// Stroke geometry of the score style.
    pub strokes: Strokes,
}

/// The chord event a grace note belongs to: itself otherwise.
fn host<'a>(context: &StaffContext<'a>, event: &'a Atom) -> &'a Atom {
    if !event.grace {
        return event;
    }
    context
        .events
        .iter()
        .map(|(_, other)| *other)
        .find(|other| {
            !other.grace
                && other.measure == event.measure
                && other.segment == event.segment
                && other.voice == event.voice
        })
        .unwrap_or(event)
}

/// `Measure::hasVoices` (`measure.cpp:2360-2419`): a chord or rest of the
/// second to fourth voice sounds during the event.
fn has_voices(context: &StaffContext, event: &Atom) -> bool {
    let event = host(context, event);
    let end = event.tick + event.ticks.max(1);
    context.events.iter().any(|(_, other)| {
        other.measure == event.measure
            && other.voice % 4 != 0
            && other.ticks > 0
            && other.tick < end
            && event.tick < other.tick + other.ticks
    })
}

/// `leaveSpaceForTie` (`chordlayout.cpp:3330-3349`): the outer note on that
/// side has a tie curving the same way.
fn tie_on(context: &StaffContext, note: crate::identity::NoteIdentity, up: bool) -> bool {
    context.atoms.iter().any(|atom| {
        atom.curves.iter().any(|curve| {
            curve.kind == CurveKind::Tie
                && curve.up == up
                && (curve.start.note == Some(note) || curve.end.note == Some(note))
        })
    })
}

/// The geometry of one chord event, as `place_chord` draws it.
pub(crate) fn geometry(context: &StaffContext, index: usize) -> Option<Chord> {
    let (_, event) = context.events[index];
    let atom = event.chord.as_ref()?;
    let top_note = atom.notes.first()?;
    let bottom_note = atom.notes.last()?;
    let own = intrinsic_mag(atom);
    let size = scaled(own, context.mag);
    let beam = context.stems.get(index).copied().flatten();
    let up = beam.map_or(atom.stem_up, |(up, _)| up);
    let head_box = |name: &str| glyph(name).map_or([0; 4], |g| g.bbox);
    let heads = atom
        .notes
        .iter()
        .zip(crate::seconds::head_shifts(
            &atom.notes,
            up,
            size,
            context.strokes,
        ))
        .map(|(note, shift)| {
            let bbox = head_box(note.head);
            let width = scaled(units_to_fixed(bbox[2] - bbox[0]), size);
            Head {
                line: note.line,
                x: shift,
                width,
                height: scaled(units_to_fixed(bbox[3] - bbox[1]), own),
            }
        })
        .collect();
    let beamed = context.beam_ends.get(index).is_some_and(Option::is_some);
    let stem = has_stem(atom.duration).then(|| {
        let length = beam.map_or(atom.stem_len, |(_, length)| length);
        let anchor = if up { bottom_note } else { top_note };
        let tip = anchor.line * HALF_SP + if up { -length } else { length };
        let hook = beam
            .is_none()
            .then(|| crate::atoms::flag_name(atom.duration, up))
            .flatten()
            .and_then(glyph)
            .map(|g| {
                let at = |value| scaled(units_to_fixed(value), own);
                (tip - at(g.bbox[3]), tip - at(g.bbox[1]))
            });
        Stem {
            width: scaled(context.strokes.stem_width, own),
            tip,
            hook,
        }
    });
    Some(Chord {
        heads,
        up,
        stem,
        beamed,
        has_voices: has_voices(context, event),
        tie_above: tie_on(context, top_note.id, true),
        tie_below: tie_on(context, bottom_note.id, false),
        lines: context.lines,
        own,
        odd_voice: event.voice % 2 == 1,
    })
}

/// Draws the articulations of one staff on one system.
pub(crate) fn place_system(out: &mut DisplayList, context: &StaffContext) -> Vec<EventSigns> {
    let mut events = alloc::vec![EventSigns::default(); context.events.len()];
    // What is already drawn on the staff, except what MuseScore keeps out of
    // the skyline here (staff and bar lines).
    let staff_items = context.staff_start..out.items.len();
    // The signs of the other segments are ignored by the autoplacement
    // (`autoplace.cpp`).
    let mut placed: Vec<((usize, u16), Box4)> = Vec::new();
    for (index, &(x, event)) in context.events.iter().enumerate() {
        if event.articulations.is_empty() && event.ornaments.is_empty() {
            continue;
        }
        let list = sources(&event.articulations, &event.ornaments);
        if list.is_empty() {
            continue;
        }
        let Some(chord) = geometry(context, index) else {
            continue;
        };
        let mut signs = layout_close(&chord, &list);
        layout_outer(&chord, &mut signs);
        let segment = (event.measure, event.segment);
        // The signs follow their chord to the staff it is drawn on.
        let staff_y = context.y + event.dy;
        let absolute = |(x0, y0, x1, y1): Box4| (x + x0, y0, x + x1, y1);
        for sign in signs.iter().filter(|sign| sign.symbol.close_to_note()) {
            placed.extend(sign.shape().into_iter().map(|b| (segment, absolute(b))));
        }
        for sign in signs.iter_mut().filter(|sign| !sign.symbol.close_to_note()) {
            let span = (x + sign.x, x + sign.x + sign.width);
            let mut obstacles = Vec::new();
            for item in &out.items[staff_items.clone()] {
                if !matches!(
                    item.kind,
                    ItemKind::StaffLine | ItemKind::BarLine | ItemKind::Text
                ) {
                    item_boxes(item, out, staff_y, span, &mut obstacles);
                }
            }
            obstacles.extend(
                placed
                    .iter()
                    .filter(|(at, _)| *at == segment)
                    .map(|&(_, b)| b),
            );
            // The staff lines are in the skyline too (`systemlayout.cpp:1617`).
            // A sign placed by `layoutArticulations2` clears them already;
            // the accidental under an ornament does not.
            if matches!(sign.symbol, Symbol::Ornament(_)) {
                let half = context.strokes.staff_line_width / 2;
                let bottom = (context.lines - 1) * SP + half;
                obstacles.push((span.0, -half, span.1, bottom));
            }
            let mut shifted = *sign;
            shifted.x += x;
            autoplace(&mut shifted, &obstacles);
            sign.y = shifted.y;
            placed.extend(sign.shape().into_iter().map(|b| (segment, absolute(b))));
        }
        out.set_measure(event.measure, context.part);
        out.set_note(Some(event.id));
        events[index].chord_up = chord.up;
        for sign in &signs {
            if let Some(glyph) = glyph_index(sign.symbol.glyph(sign.up)) {
                events[index].signs.push(PlacedSign {
                    item: out.items.len(),
                    items: 1 + sign.accidentals.iter().flatten().count(),
                    close: sign.symbol.close_to_note(),
                    up: sign.up,
                    center: x + sign.x + sign.width / 2,
                    y: staff_y + sign.y,
                    height: sign.height(),
                    boxes: sign
                        .shape()
                        .into_iter()
                        .map(|(x0, y0, x1, y1)| (x + x0, staff_y + y0, x + x1, staff_y + y1))
                        .collect(),
                });
                let kind = match sign.symbol {
                    Symbol::Ornament(_) => ItemKind::Ornament,
                    _ => ItemKind::Articulation,
                };
                out.push(DisplayItem::glyph_mag(
                    kind,
                    glyph,
                    x + sign.x,
                    staff_y + sign.y,
                    chord.own,
                ));
                for accidental in sign.accidentals.iter().flatten() {
                    out.push(DisplayItem::glyph_mag(
                        ItemKind::Accidental,
                        accidental.glyph,
                        x + sign.x + accidental.x,
                        staff_y + sign.y + accidental.y,
                        ornaments::accidental_mag(chord.own),
                    ));
                }
            }
        }
        out.set_note(None);
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A chord of black heads on `lines` (top first), stem of 3.5 sp.
    fn chord(lines: &[i32], up: bool) -> Chord {
        let heads = lines
            .iter()
            .map(|&line| Head {
                line,
                x: 0,
                width: 1208,
                height: 1024,
            })
            .collect::<Vec<_>>();
        let anchor = if up { lines[lines.len() - 1] } else { lines[0] };
        Chord {
            heads,
            up,
            stem: Some(Stem {
                width: Strokes::default().stem_width,
                tip: anchor * HALF_SP + if up { -7 * HALF_SP } else { 7 * HALF_SP },
                hook: None,
            }),
            beamed: false,
            has_voices: false,
            tie_above: false,
            tie_below: false,
            lines: 5,
            own: 1024,
            odd_voice: false,
        }
    }

    fn sign(symbol: Symbol) -> Source {
        Source {
            symbol,
            anchor: ArticulationAnchor::Auto,
            up: true,
            accidentals: [None; 2],
        }
    }

    /// Vertical centre of the glyph, which the 4.7.4 SVG reports.
    fn center(sign: Sign) -> i32 {
        sign.y + (sign.top + sign.bottom) / 2
    }

    fn close(chord: &Chord, symbol: Symbol) -> Sign {
        layout_close(chord, &[sign(symbol)])[0]
    }

    fn near(value: i32, expected: i32) -> bool {
        (value - expected).abs() <= 2
    }

    #[test]
    fn inside_the_staff_the_sign_sits_between_two_lines() {
        // `((line & ~1) + 3) * lineDist` (`chordlayout.cpp`): G4 (line 6),
        // stem up, puts the staccato 4.5 sp below the top line, A4 (line 5)
        // the tenuto at 3.5 sp; `signe-articulations` measure 1 in the 4.7.4
        // SVG.
        let staccato = close(&chord(&[6], true), Symbol::Staccato);
        assert!(!staccato.up);
        assert!(near(center(staccato), 9 * HALF_SP));
        let tenuto = close(&chord(&[5], true), Symbol::Tenuto);
        assert!(near(center(tenuto), 7 * HALF_SP));
        // Above, stem down, D5 (line 2): `(((line + 1) & ~1) - 3) * lineDist`
        // is -0.5 sp (same SVG, measure 2).
        let above = close(&chord(&[2], false), Symbol::Staccato);
        assert!(above.up);
        assert!(near(center(above), -HALF_SP));
    }

    #[test]
    fn outside_the_staff_the_sign_keeps_its_head_distance() {
        // `downPos + headHeight / 2 + propertyDistanceHead`: A3, line 11.
        let staccato = close(&chord(&[11], true), Symbol::Staccato);
        assert_eq!(staccato.y, 11 * HALF_SP + HALF_SP + HEAD_DISTANCE);
    }

    #[test]
    fn a_forced_direction_puts_the_sign_on_the_stem_side() {
        // Stem tip of G4 is at -0.5 sp: `line == -2`, below zero, so the
        // tip minus `propertyDistanceStem` (`chordlayout.cpp`).
        let mut source = sign(Symbol::Staccato);
        source.anchor = ArticulationAnchor::Up;
        let chord = chord(&[6], true);
        let placed = layout_close(&chord, &[source])[0];
        assert_eq!(placed.y, -HALF_SP - STEM_DISTANCE);
        // Horizontally halfway between the stem and the head centre,
        // measured from the head's right edge (`AVERAGE`).
        assert_eq!(
            chord.stem_side_x(),
            1208 - (Strokes::default().stem_width / 2 + 604) / 2
        );
        assert_eq!(placed.x, chord.stem_side_x() - placed.width / 2);
    }

    #[test]
    fn a_hook_is_cleared_like_a_longer_stem() {
        // The flag's box replaces the stem end (`chordlayout.cpp`).
        let mut source = sign(Symbol::Staccato);
        source.anchor = ArticulationAnchor::Up;
        let mut chord = chord(&[2], true);
        let tip = 2 * HALF_SP - 7 * HALF_SP;
        chord.stem.as_mut().unwrap().hook = Some((tip - 100, tip + 3000));
        let placed = layout_close(&chord, &[source])[0];
        assert_eq!(placed.y, tip - 100 - STEM_DISTANCE);
    }

    #[test]
    fn a_second_sign_on_the_same_side_stacks_by_one_space() {
        // `if (headSide && downLine < staffBottom) y += spatium`.
        let signs = layout_close(
            &chord(&[4], true),
            &[sign(Symbol::Tenuto), sign(Symbol::Staccato)],
        );
        assert!(near(center(signs[0]), 7 * HALF_SP));
        assert!(near(center(signs[1]), 9 * HALF_SP));
    }

    #[test]
    fn a_tie_on_the_same_side_pushes_the_sign_away() {
        // `leaveSpaceForTie`: an odd line is rounded away from the head.
        let mut chord = chord(&[5], true);
        chord.tie_below = true;
        let staccato = close(&chord, Symbol::Staccato);
        assert!(near(center(staccato), 9 * HALF_SP));
        // Outside the staff the extra 0.4 sp is added.
        let mut low = self::chord(&[10], true);
        low.tie_below = true;
        let staccato = close(&low, Symbol::Staccato);
        assert_eq!(
            staccato.y,
            10 * HALF_SP + HALF_SP + HEAD_DISTANCE + STACCATO_TIE_DISTANCE
        );
    }

    #[test]
    fn several_voices_put_the_sign_on_the_stem_side() {
        // `hasVoices` with anchor AUTO: the sign follows the stem.
        let mut chord = chord(&[1], true);
        chord.has_voices = true;
        assert!(close(&chord, Symbol::Staccato).up);
        chord.has_voices = false;
        assert!(!close(&chord, Symbol::Staccato).up);
    }

    #[test]
    fn a_beam_close_to_the_line_space_moves_the_sign_a_space_further() {
        // Stem down with a tip 0.34 sp above the middle of a space:
        // `dist < stemSideDistance` with a beam adds two positions.
        let mut source = sign(Symbol::Staccato);
        source.anchor = ArticulationAnchor::Down;
        let mut chord = chord(&[-1], false);
        chord.stem.as_mut().unwrap().tip = 5 * HALF_SP - 350;
        let plain = layout_close(&chord, &[source])[0];
        chord.beamed = true;
        let beamed = layout_close(&chord, &[source])[0];
        assert_eq!(beamed.y - plain.y, SP);
    }

    #[test]
    fn a_grace_note_has_a_smaller_sign() {
        // `Articulation::mag` = the chord's mag (`articulation.cpp`).
        let mut grace = chord(&[6], true);
        grace.own = crate::grace::GRACE_MAG;
        let small = close(&grace, Symbol::Staccato);
        let full = close(&chord(&[6], true), Symbol::Staccato);
        assert!(small.width < full.width);
        assert!(near(center(small), center(full)));
    }

    fn outer(chord: &Chord, symbols: &[Symbol]) -> Vec<Sign> {
        let sources: Vec<Source> = symbols.iter().map(|&s| sign(s)).collect();
        let mut signs = layout_close(chord, &sources);
        layout_outer(chord, &mut signs);
        signs
    }

    #[test]
    fn an_accent_goes_outside_the_staff() {
        // `staffBotY = staffHeight + propertyDistanceHead`: F4 (line 7),
        // stem up, accent below; F5 (line 0), stem down, above.
        let below = outer(&chord(&[7], true), &[Symbol::Accent])[0];
        assert!(!below.up);
        assert_eq!(below.y, 4 * SP + HEAD_DISTANCE);
        let above = outer(&chord(&[2], false), &[Symbol::Accent])[0];
        assert!(above.up);
        assert_eq!(above.y, -HEAD_DISTANCE);
        // On the top line the head's edge rules.
        let top = outer(&chord(&[0], false), &[Symbol::Accent])[0];
        assert_eq!(top.y, -HALF_SP - HEAD_DISTANCE);
        // Below a note under the staff, the head's edge rules.
        let low = outer(&chord(&[11], true), &[Symbol::Accent])[0];
        assert_eq!(low.y, 11 * HALF_SP + HALF_SP + HEAD_DISTANCE);
    }

    #[test]
    fn on_the_stem_side_the_stem_tip_is_cleared() {
        // `chordTopY = stem top - propertyDistanceStem` for a marcato, which
        // goes above even on a stem-up chord, centred between stem and head.
        let chord = chord(&[1], true);
        let marcato = outer(&chord, &[Symbol::Marcato])[0];
        assert_eq!(marcato.y, HALF_SP - 7 * HALF_SP - STEM_DISTANCE);
        assert_eq!(marcato.x, chord.stem_side_x() - marcato.width / 2);
        // A bow is not a basic articulation: centred on the head.
        let bow = outer(&chord, &[Symbol::UpBow])[0];
        assert_eq!(bow.x, chord.center_x() - bow.width / 2);
    }

    #[test]
    fn a_second_outer_sign_stacks_beyond_the_first() {
        // `staffTopY = a.y - a.height - minDist`.
        let signs = outer(&chord(&[2], false), &[Symbol::Marcato, Symbol::UpBow]);
        assert_eq!(signs[1].y, signs[0].y - signs[0].height() - MIN_DISTANCE);
    }

    #[test]
    fn an_accent_outside_the_staff_kerns_on_the_staccato() {
        // A staccato below A3 (line 11), then an accent: `stacAccentKern`
        // 0.2 sp after the close sign's `minDist`.
        let signs = outer(&chord(&[11], true), &[Symbol::Staccato, Symbol::Accent]);
        let below = signs[0].y + signs[0].height() + MIN_DISTANCE;
        assert_eq!(signs[1].y, below - STACCATO_ACCENT_KERN);
        // Inside the staff there is no kern.
        let signs = outer(&chord(&[5], true), &[Symbol::Staccato, Symbol::Accent]);
        assert_eq!(signs[1].y, 4 * SP + HEAD_DISTANCE);
    }

    #[test]
    fn autoplace_keeps_the_minimal_distance_to_what_is_there() {
        let mut marcato = outer(&chord(&[2], false), &[Symbol::Marcato])[0];
        let (y, x) = (marcato.y, marcato.x);
        autoplace(&mut marcato, &[(x, -900, x + 100, 0)]);
        assert_eq!(marcato.y, -900 - MIN_DISTANCE);
        // Clear of it horizontally, nothing moves.
        marcato.y = y;
        autoplace(&mut marcato, &[(x - 500, -900, x, 0)]);
        assert_eq!(marcato.y, y);
    }

    fn signs_below(close: bool) -> EventSigns {
        EventSigns {
            chord_up: true,
            signs: alloc::vec![PlacedSign {
                items: 1,
                item: 0,
                close,
                up: false,
                center: 600,
                y: 4000,
                height: 320,
                boxes: alloc::vec![(440, 4000, 760, 4320)],
            }],
        }
    }

    #[test]
    fn a_slur_on_the_head_side_starts_beyond_the_staccato() {
        // `a.y + a.height / 2 * __up + 0.5 sp * __up`, x on the sign's centre
        // moved 0.1 sp inwards (`fixArticulations`).
        let (mut x, mut y) = (1200, 3000);
        signs_below(true).anchor(false, 102, &mut x, &mut y);
        assert_eq!((x, y), (702, 4000 + 160 + HALF_SP));
        // A slur on the stem side ignores a sign next to the head.
        let (mut x, mut y) = (1200, 3000);
        signs_below(true).anchor(true, 102, &mut x, &mut y);
        assert_eq!((x, y), (1200, 3000));
    }

    #[test]
    fn an_outer_sign_leaves_the_slur_its_minimal_distance() {
        // `minDist + max(sShape.minVerticalDistance(aShape), 0)`.
        let sign = [(0, 1000, 500, 1500)];
        let inner = [(0, 400, 500, 500)];
        assert_eq!(slur_shift(&sign, false, &inner, false), None);
        let across = [(0, 800, 500, 1200)];
        assert_eq!(
            slur_shift(&sign, false, &across, false),
            Some(MIN_DISTANCE + 200)
        );
        assert_eq!(slur_shift(&sign, true, &[(600, 0, 700, 9000)], true), None);
    }

    #[test]
    fn split_halves_are_drawn_as_the_combined_glyph() {
        let mut staccato = Articulation::new(ArticulationType::Staccato);
        let mut accent = Articulation::new(ArticulationType::Accent);
        // Two separate signs stay two signs.
        assert_eq!(sources(&[staccato.clone(), accent.clone()], &[]).len(), 2);
        accent.joined = true;
        assert_eq!(
            sources(&[staccato.clone(), accent.clone()], &[]),
            [sign(Symbol::AccentStaccato)]
        );
        // A hidden first half leaves the second one alone.
        staccato.visible = false;
        assert_eq!(
            sources(&[staccato, accent.clone()], &[]),
            sources(&[Articulation::new(ArticulationType::Accent)], &[])
        );
        // So does one that is not drawn.
        let fermata = Articulation::new(ArticulationType::Fermata);
        let tenuto = Articulation::new(ArticulationType::Tenuto);
        assert_eq!(sources(&[tenuto, fermata, accent], &[]).len(), 2);
    }
}
