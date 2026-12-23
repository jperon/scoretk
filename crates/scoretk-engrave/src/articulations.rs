// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/chordlayout.cpp`
// (`layoutArticulations`) and `src/engraving/dom/articulation.cpp` of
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

//! Chord articulations.
//!
//! Positions are computed in the staff's own unscaled coordinates (y = 0 on
//! the top line, like the rest of the page pass before `scale_staff_range`);
//! x offsets are relative to the chord's x and already follow the magnitude.
//! A sign's position is its glyph origin, as `EngravingItem::pos()`.

use alloc::vec::Vec;

use scoretk_core::model::{Articulation, ArticulationAnchor, ArticulationType};
use scoretk_smufl::{glyph, glyph_index, units_to_fixed};

use crate::atoms::{has_stem, Atom, MeasureAtom};
use crate::curves::CurveKind;
use crate::display::{DisplayItem, DisplayList, ItemKind};
use crate::grace::{intrinsic_mag, scaled};
use crate::layout::mirrored_heads;
use crate::style::{HALF_SP, SP, STEM_WIDTH};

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
        )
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

/// One articulation of a chord as the source gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Source {
    symbol: Symbol,
    anchor: ArticulationAnchor,
    up: bool,
}

/// The visible signs of a chord, the split halves joined back.
fn sources(articulations: &[Articulation]) -> Vec<Source> {
    let mut list: Vec<Source> = Vec::new();
    let mut joinable = false;
    for articulation in articulations.iter().filter(|a| a.visible) {
        let Some(symbol) = Symbol::of(&articulation.kind) else {
            joinable = false;
            continue;
        };
        let next = Source {
            symbol,
            anchor: articulation.anchor,
            up: articulation.up,
        };
        if joinable {
            if let Some(last) = list.last_mut() {
                if last.anchor == next.anchor && last.up == next.up {
                    if let Some(joined) = Symbol::join(last.symbol, next.symbol) {
                        last.symbol = joined;
                        joinable = false;
                        continue;
                    }
                }
            }
        }
        list.push(next);
        joinable = true;
    }
    list
}

/// One notehead of the chord.
#[derive(Clone, Copy, Debug)]
struct Head {
    line: i32,
    /// Left edge, relative to the chord's x.
    x: i32,
    width: i32,
    height: i32,
}

#[derive(Clone, Copy, Debug)]
struct Stem {
    width: i32,
    /// The free end of the stem.
    tip: i32,
    /// Top and bottom of the flag at that end.
    hook: Option<(i32, i32)>,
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
struct Chord {
    /// Top head first.
    heads: Vec<Head>,
    up: bool,
    stem: Option<Stem>,
    beamed: bool,
    /// `Measure::hasVoices` over the chord's duration.
    has_voices: bool,
    /// A tie leaves room above / below (`leaveSpaceForTie`).
    tie_above: bool,
    tie_below: bool,
    /// Staff lines.
    lines: i32,
    /// `Chord::intrinsicMag`.
    own: i32,
}

impl Chord {
    fn up_head(&self) -> Head {
        self.heads[0]
    }

    fn down_head(&self) -> Head {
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
        }
    }

    fn height(&self) -> i32 {
        self.bottom - self.top
    }
}

/// Direction of one sign (`layoutArticulations`, `chordlayout.cpp:825-842`).
fn direction(chord: &Chord, source: Source) -> bool {
    match source.anchor {
        ArticulationAnchor::Up => true,
        ArticulationAnchor::Down => false,
        ArticulationAnchor::Auto if source.symbol.other_group() => true,
        ArticulationAnchor::Auto if chord.has_voices => chord.up,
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
fn geometry(context: &StaffContext, index: usize) -> Option<Chord> {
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
        .zip(mirrored_heads(atom))
        .map(|(note, mirrored)| {
            let bbox = head_box(note.head);
            let width = scaled(units_to_fixed(bbox[2] - bbox[0]), size);
            Head {
                line: note.line,
                x: match (mirrored, up) {
                    (false, _) => 0,
                    (true, true) => -width,
                    (true, false) => width,
                },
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
            width: scaled(STEM_WIDTH, own),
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
    })
}

/// Draws the articulations of one staff on one system.
pub(crate) fn place_system(out: &mut DisplayList, context: &StaffContext) {
    for (index, &(x, event)) in context.events.iter().enumerate() {
        if event.articulations.is_empty() {
            continue;
        }
        let list = sources(&event.articulations);
        if list.is_empty() {
            continue;
        }
        let Some(chord) = geometry(context, index) else {
            continue;
        };
        out.set_measure(event.measure, context.part);
        out.set_note(Some(event.id));
        for sign in layout_close(&chord, &list) {
            if !sign.symbol.close_to_note() {
                continue;
            }
            if let Some(glyph) = glyph_index(sign.symbol.glyph(sign.up)) {
                out.push(DisplayItem::glyph_mag(
                    ItemKind::Articulation,
                    glyph,
                    x + sign.x,
                    context.y + sign.y,
                    chord.own,
                ));
            }
        }
        out.set_note(None);
    }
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
                width: STEM_WIDTH,
                tip: anchor * HALF_SP + if up { -7 * HALF_SP } else { 7 * HALF_SP },
                hook: None,
            }),
            beamed: false,
            has_voices: false,
            tie_above: false,
            tie_below: false,
            lines: 5,
            own: 1024,
        }
    }

    fn sign(symbol: Symbol) -> Source {
        Source {
            symbol,
            anchor: ArticulationAnchor::Auto,
            up: true,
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
        assert_eq!(chord.stem_side_x(), 1208 - (STEM_WIDTH / 2 + 604) / 2);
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

    #[test]
    fn split_halves_are_drawn_as_the_combined_glyph() {
        let mut staccato = Articulation::new(ArticulationType::Staccato);
        let accent = Articulation::new(ArticulationType::Accent);
        assert_eq!(
            sources(&[staccato.clone(), accent.clone()]),
            [sign(Symbol::AccentStaccato)]
        );
        staccato.anchor = ArticulationAnchor::Down;
        assert_eq!(sources(&[staccato, accent]).len(), 2);
    }
}
