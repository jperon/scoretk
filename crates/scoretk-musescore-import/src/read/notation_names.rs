// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `TConv::fromXml` (`engraving/types/typesconv.cpp:1252-1270`),
// Copyright (C) MuseScore Limited and others, modifié (réécrit en Rust) en 2026.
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

//! Traduction des noms SMuFL et des valeurs MuseScore vers le modèle.
//!
//! Ces fonctions sont partagées par les lecteurs 3.x et 4.x : les deux
//! formats écrivent les mêmes noms de symboles, seuls les conteneurs XML
//! diffèrent. Elles ne manipulent que des chaînes, ce qui évite de coupler les
//! deux lecteurs.

use scoretk_core::model::{
    ArpeggioType, Articulation, ArticulationAnchor, ArticulationType, BreathType, ChordLineType,
    FermataType, GlissandoType, LineStyle, NoteHeadGroup, NoteHeadType, Ornament, OrnamentType,
    Placement, TrillType,
};

/// Groupe de tête de note (`<head>`), nom de groupe ou entier de
/// compatibilité (`TConv::fromXml`, `types/typesconv.cpp:1252-1270`).
pub(crate) fn note_head_group(name: &str) -> Option<NoteHeadGroup> {
    let named = match name {
        "normal" | "auto" => Some(NoteHeadGroup::Normal),
        "cross" => Some(NoteHeadGroup::Cross),
        "plus" => Some(NoteHeadGroup::Plus),
        "xcircle" => Some(NoteHeadGroup::XCircle),
        "withx" => Some(NoteHeadGroup::WithX),
        "triangle-up" => Some(NoteHeadGroup::TriangleUp),
        "triangle-down" => Some(NoteHeadGroup::TriangleDown),
        "slashed1" => Some(NoteHeadGroup::Slashed1),
        "slashed2" => Some(NoteHeadGroup::Slashed2),
        "diamond" => Some(NoteHeadGroup::Diamond),
        "diamond-old" => Some(NoteHeadGroup::DiamondOld),
        "circled" => Some(NoteHeadGroup::Circled),
        "circled-large" => Some(NoteHeadGroup::CircledLarge),
        "large-arrow" => Some(NoteHeadGroup::LargeArrow),
        "altbrevis" => Some(NoteHeadGroup::BrevisAlt),
        "slash" => Some(NoteHeadGroup::Slash),
        "large-diamond" => Some(NoteHeadGroup::LargeDiamond),
        "do" => Some(NoteHeadGroup::Do),
        "re" => Some(NoteHeadGroup::Re),
        "mi" => Some(NoteHeadGroup::Mi),
        "fa" => Some(NoteHeadGroup::Fa),
        "sol" => Some(NoteHeadGroup::Sol),
        "la" => Some(NoteHeadGroup::La),
        "ti" => Some(NoteHeadGroup::Ti),
        "heavy-cross" => Some(NoteHeadGroup::HeavyCross),
        "heavy-cross-hat" => Some(NoteHeadGroup::HeavyCrossHat),
        _ => None,
    };
    if named.is_some() {
        return named;
    }
    if let Ok(value) = name.parse::<i64>() {
        // `NoteHeadGroup` order of `engraving/types/types.h:470-557`.
        return Some(match value {
            0 => NoteHeadGroup::Normal,
            1 => NoteHeadGroup::Cross,
            2 => NoteHeadGroup::Plus,
            3 => NoteHeadGroup::XCircle,
            4 => NoteHeadGroup::WithX,
            5 => NoteHeadGroup::TriangleUp,
            6 => NoteHeadGroup::TriangleDown,
            7 => NoteHeadGroup::Slashed1,
            8 => NoteHeadGroup::Slashed2,
            9 => NoteHeadGroup::Diamond,
            10 => NoteHeadGroup::DiamondOld,
            11 => NoteHeadGroup::Circled,
            12 => NoteHeadGroup::CircledLarge,
            13 => NoteHeadGroup::LargeArrow,
            14 => NoteHeadGroup::BrevisAlt,
            15 => NoteHeadGroup::Slash,
            16 => NoteHeadGroup::LargeDiamond,
            17 => NoteHeadGroup::Sol,
            18 => NoteHeadGroup::La,
            19 => NoteHeadGroup::Fa,
            20 => NoteHeadGroup::Mi,
            21 => NoteHeadGroup::Do,
            22 => NoteHeadGroup::Re,
            23 => NoteHeadGroup::Ti,
            24 => NoteHeadGroup::HeavyCross,
            25 => NoteHeadGroup::HeavyCrossHat,
            26 => NoteHeadGroup::Other("do-walker".to_owned()),
            27 => NoteHeadGroup::Other("re-walker".to_owned()),
            28 => NoteHeadGroup::Other("ti-walker".to_owned()),
            29 => NoteHeadGroup::Other("do-funk".to_owned()),
            30 => NoteHeadGroup::Other("re-funk".to_owned()),
            31 => NoteHeadGroup::Other("ti-funk".to_owned()),
            32 => NoteHeadGroup::Other("do-name".to_owned()),
            33 => NoteHeadGroup::Other("di-name".to_owned()),
            34 => NoteHeadGroup::Other("ra-name".to_owned()),
            35 => NoteHeadGroup::Other("re-name".to_owned()),
            36 => NoteHeadGroup::Other("ri-name".to_owned()),
            37 => NoteHeadGroup::Other("me-name".to_owned()),
            38 => NoteHeadGroup::Other("mi-name".to_owned()),
            39 => NoteHeadGroup::Other("fa-name".to_owned()),
            40 => NoteHeadGroup::Other("fi-name".to_owned()),
            41 => NoteHeadGroup::Other("se-name".to_owned()),
            42 => NoteHeadGroup::Other("sol-name".to_owned()),
            43 => NoteHeadGroup::Other("le-name".to_owned()),
            44 => NoteHeadGroup::Other("la-name".to_owned()),
            45 => NoteHeadGroup::Other("li-name".to_owned()),
            46 => NoteHeadGroup::Other("te-name".to_owned()),
            47 => NoteHeadGroup::Other("ti-name".to_owned()),
            48 => NoteHeadGroup::Other("si-name".to_owned()),
            49 => NoteHeadGroup::Other("a-sharp-name".to_owned()),
            50 => NoteHeadGroup::Other("a-name".to_owned()),
            51 => NoteHeadGroup::Other("a-flat-name".to_owned()),
            52 => NoteHeadGroup::Other("b-sharp-name".to_owned()),
            53 => NoteHeadGroup::Other("b-name".to_owned()),
            54 => NoteHeadGroup::Other("b-flat-name".to_owned()),
            55 => NoteHeadGroup::Other("c-sharp-name".to_owned()),
            56 => NoteHeadGroup::Other("c-name".to_owned()),
            57 => NoteHeadGroup::Other("c-flat-name".to_owned()),
            58 => NoteHeadGroup::Other("d-sharp-name".to_owned()),
            59 => NoteHeadGroup::Other("d-name".to_owned()),
            60 => NoteHeadGroup::Other("d-flat-name".to_owned()),
            61 => NoteHeadGroup::Other("e-sharp-name".to_owned()),
            62 => NoteHeadGroup::Other("e-name".to_owned()),
            63 => NoteHeadGroup::Other("e-flat-name".to_owned()),
            64 => NoteHeadGroup::Other("f-sharp-name".to_owned()),
            65 => NoteHeadGroup::Other("f-name".to_owned()),
            66 => NoteHeadGroup::Other("f-flat-name".to_owned()),
            67 => NoteHeadGroup::Other("g-sharp-name".to_owned()),
            68 => NoteHeadGroup::Other("g-name".to_owned()),
            69 => NoteHeadGroup::Other("g-flat-name".to_owned()),
            70 => NoteHeadGroup::Other("h-name".to_owned()),
            71 => NoteHeadGroup::Other("h-sharp-name".to_owned()),
            72 => NoteHeadGroup::Other("swiss-rudiments-flam".to_owned()),
            73 => NoteHeadGroup::Other("swiss-rudiments-double".to_owned()),
            74 => NoteHeadGroup::Other("custom".to_owned()),
            _ => return None,
        });
    }
    Some(NoteHeadGroup::Other(name.to_owned()))
}

/// Tête de note demandée par `<headType>` (`NoteHeadType` résolu).
///
/// Le nom est celui qu'écrit `TConv::toXml` : il apparaît tel quel dans les
/// `.mscx` 3.6 (`<headType>whole</headType>`) comme dans les 4.x.
pub(crate) fn head_type(name: &str) -> Option<NoteHeadType> {
    Some(match name {
        "auto" => NoteHeadType::Auto,
        "breve" => NoteHeadType::Breve,
        "whole" => NoteHeadType::Whole,
        "half" => NoteHeadType::Half,
        "quarter" => NoteHeadType::Quarter,
        _ => return None,
    })
}

/// Découpe un nom SMuFL en base et ancre verticale.
///
/// MuseScore encode l'ancre dans le suffixe `Above` / `Below` du nom.
pub(crate) fn split_anchor(name: &str) -> (&str, ArticulationAnchor) {
    if let Some(base) = name.strip_suffix("Below") {
        (base, ArticulationAnchor::Down)
    } else if let Some(base) = name.strip_suffix("Above") {
        (base, ArticulationAnchor::Up)
    } else {
        (name, ArticulationAnchor::Auto)
    }
}

/// Articulations produites par un nom SMuFL.
///
/// MuseScore éclate les articulations composées en deux symboles simples à la
/// lecture (`splitArticulations`, `engraving/dom/articulation.cpp`) : un
/// `articTenutoStaccatoBelow` devient un staccato et un tenuto, tous deux
/// ancrés en dessous. L'ordre retenu est celui du corpus de référence
/// (`staccato` avant `tenuto`, `tenuto` avant `accent`).
pub(crate) fn articulations(name: &str) -> Vec<(ArticulationType, ArticulationAnchor)> {
    let (base, anchor) = split_anchor(name);
    let (first, second) = match base {
        "articAccentStaccato" => (ArticulationType::Staccato, ArticulationType::Accent),
        "articTenutoAccent" => (ArticulationType::Tenuto, ArticulationType::Accent),
        "articTenutoStaccato" => (ArticulationType::Staccato, ArticulationType::Tenuto),
        "articMarcatoStaccato" => (ArticulationType::Staccato, ArticulationType::Marcato),
        "articMarcatoTenuto" => (ArticulationType::Tenuto, ArticulationType::Marcato),
        _ => {
            return simple_articulation(base, anchor)
                .map(|kind| vec![(kind, anchor)])
                .unwrap_or_default()
        }
    };
    vec![(first, anchor), (second, anchor)]
}

/// Articulation simple, sans éclatement.
fn simple_articulation(base: &str, anchor: ArticulationAnchor) -> Option<ArticulationType> {
    let _ = anchor;
    Some(match base {
        "articStaccato" => ArticulationType::Staccato,
        "articStaccatissimo" | "articStaccatissimoWedge" => ArticulationType::Staccatissimo,
        "articAccent" => ArticulationType::Accent,
        "articMarcato" => ArticulationType::Marcato,
        "articTenuto" => ArticulationType::Tenuto,
        "articStress" => ArticulationType::Stress,
        "articUnstress" => ArticulationType::Unstress,
        "articSoftAccent" => ArticulationType::SoftAccent,
        "articSoftAccentStaccato" => ArticulationType::SoftAccentStaccato,
        "articSoftAccentTenuto" => ArticulationType::SoftAccentTenuto,
        "articSoftAccentTenutoStaccato" => ArticulationType::SoftAccentTenutoStaccato,
        "articStaccatissimoStroke" => ArticulationType::Spiccato,
        "fermata" => ArticulationType::Fermata,
        "fermataShort" => ArticulationType::FermataShort,
        "fermataLong" => ArticulationType::FermataLong,
        "fermataVeryShort" => ArticulationType::FermataVeryShort,
        "fermataVeryLong" => ArticulationType::FermataVeryLong,
        "breathMarkComma" | "breathMark" => ArticulationType::BreathMark,
        "caesura" | "caesuraCurved" | "caesuraShort" => ArticulationType::Caesura,
        "stringsUpBow" | "articUpBow" => ArticulationType::UpBow,
        "stringsDownBow" | "articDownBow" => ArticulationType::DownBow,
        "stringsHarmonic" | "articHarmonic" => ArticulationType::Harmonic,
        "brassMuteOpen" | "articOpen" => ArticulationType::Open,
        "brassMuteClosed" | "articStopped" => ArticulationType::Stopped,
        "pluckedSnapPizzicato" | "articSnapPizzicato" => ArticulationType::SnapPizzicato,
        // Noms des formats 2.x/3.x (`articulationNames2SymId206`,
        // `rw/read206/read206.cpp:594-652`) : `<subtype>staccato</subtype>`
        // vaut `articStaccatoAbove`, et ainsi de suite. Sans cette table, ces
        // articulations restaient `Other("staccato")` et le rendu MIDI
        // gardait le `gateTime` par défaut de l'instrument.
        "staccato" => ArticulationType::Staccato,
        "staccatissimo" => ArticulationType::Staccatissimo,
        "tenuto" => ArticulationType::Tenuto,
        "portato" => ArticulationType::Portato,
        "marcato" => ArticulationType::Marcato,
        "sforzato" => ArticulationType::Accent,
        "ouvert" => ArticulationType::Open,
        "plusstop" => ArticulationType::Stopped,
        "upbow" => ArticulationType::UpBow,
        "downbow" => ArticulationType::DownBow,
        "snappizzicato" => ArticulationType::SnapPizzicato,
        "shortfermata" => ArticulationType::FermataShort,
        "longfermata" => ArticulationType::FermataLong,
        "verylongfermata" => ArticulationType::FermataVeryLong,
        _ => return None,
    })
}

/// Point d'orgue à partir de son nom SMuFL.
pub(crate) fn fermata_type(name: &str) -> Option<FermataType> {
    let (base, _) = split_anchor(name);
    Some(match base {
        "fermata" => FermataType::Normal,
        "fermataShort" => FermataType::Short,
        "fermataLong" => FermataType::Long,
        "fermataVeryShort" => FermataType::VeryShort,
        "fermataVeryLong" => FermataType::VeryLong,
        "fermataLongHenze" => FermataType::LongHenze,
        "fermataShortHenze" => FermataType::ShortHenze,
        "curlewSign" => FermataType::Curlew,
        _ => return None,
    })
}

/// Symbole d'une respiration (`<Breath><symbol>`) vers sa nature.
///
/// Portage de `SymNames::symIdByName` (`engraving/types/symnames.cpp:798-822`,
/// utilisé par `TRead::read(Breath*)`, `rw/read400/tread.cpp:2174-2187`) : le
/// nom inconnu retombe sur la virgule, comme `Breath::Breath` initialise son
/// type à `BreathType::COMMA`.
pub(crate) fn breath_kind(symbol: &str) -> BreathType {
    match symbol {
        "caesura" => BreathType::Caesura,
        "caesuraCurved" => BreathType::CaesuraCurved,
        "caesuraShort" => BreathType::CaesuraShort,
        "caesuraThick" => BreathType::CaesuraThick,
        "caesuraSingleStroke" | "chantCaesura" => BreathType::CaesuraSingle,
        "breathMarkTick" => BreathType::Tick,
        "breathMarkUpbow" => BreathType::Upbow,
        "breathMarkSalzedo" => BreathType::Salzedo,
        _ => BreathType::Comma,
    }
}

/// Ornement à partir de son nom SMuFL.
pub(crate) fn ornament_type(name: &str) -> OrnamentType {
    match name {
        "ornamentTrill" => OrnamentType::TrillMark,
        "ornamentTurn" => OrnamentType::Turn,
        "ornamentTurnInverted" => OrnamentType::InvertedTurn,
        "ornamentTurnSlash" => OrnamentType::TurnSlash,
        "ornamentTurnUp" => OrnamentType::VerticalTurn,
        "ornamentTurnUpS" => OrnamentType::InvertedVerticalTurn,
        "ornamentMordent" => OrnamentType::Mordent,
        "ornamentShortTrill" => OrnamentType::InvertedMordent,
        "ornamentTremblement" => OrnamentType::InvertedMordentLong,
        "ornamentPrallMordent" => OrnamentType::MordentLong,
        "ornamentUpPrall" => OrnamentType::InvertedMordentLongApproachBelow,
        "ornamentPrecompMordentUpperPrefix" | "ornamentLinePrall" => {
            OrnamentType::InvertedMordentLongApproachAbove
        }
        "ornamentUpMordent" => OrnamentType::MordentLongApproachBelow,
        "ornamentDownMordent" => OrnamentType::MordentLongApproachAbove,
        "ornamentPrallDown" => OrnamentType::InvertedMordentLongDepartureBelow,
        "ornamentPrallUp" => OrnamentType::InvertedMordentLongDepartureAbove,
        "ornamentHaydn" => OrnamentType::Haydn,
        "ornamentPrecompSlide" => OrnamentType::Schleifer,
        other => OrnamentType::Other(other.to_owned()),
    }
}

/// Trille à partir de son nom MuseScore (`<Trill><subtype>`).
pub(crate) fn trill_type(name: &str) -> TrillType {
    match name {
        "trill" => TrillType::TrillLine,
        "pure" => TrillType::PureLine,
        "upprall" => TrillType::UpperPrallLine,
        "prallprall" => TrillType::PrallPrallLine,
        "downprall" => TrillType::DownPrallLine,
        _ => TrillType::TrillLine,
    }
}

/// Nombre de barres d'un trémolo et nature du trémolo.
///
/// `r8`…`r256` désignent un trémolo simple, `c8`…`c256` un trémolo à deux
/// notes (`TremoloType` dans `engraving/dom/tremolo.h`). Le type 5.0 valant
/// `r8`/`c8` sans préfixe est accepté.
pub(crate) fn tremolo_bars(name: &str) -> Option<(bool, u8)> {
    let (double, figure) = match name.as_bytes().first() {
        Some(b'c') => (true, &name[1..]),
        Some(b'r') => (false, &name[1..]),
        _ => (false, name),
    };
    let count = match figure {
        "8" => 1,
        "16" => 2,
        "32" => 3,
        "64" => 4,
        "128" => 5,
        "256" => 6,
        _ => return None,
    };
    Some((double, count))
}

/// Arpège à partir de `<subtype>` (nom ou numéro historique).
///
/// Les valeurs numériques de MuseScore 3 sont `0` normal, `1` haut, `2` bas,
/// `3` crochet ; les fichiers 4.x écrivent les mêmes numéros.
pub(crate) fn arpeggio_type(value: &str) -> ArpeggioType {
    match value.trim() {
        "1" | "up" => ArpeggioType::Up,
        "2" | "down" => ArpeggioType::Down,
        "3" | "bracket" => ArpeggioType::Bracket,
        _ => ArpeggioType::Normal,
    }
}

/// Ligne d'accord à partir de `<subtype>` (nom ou numéro).
pub(crate) fn chord_line_type(value: &str) -> Option<ChordLineType> {
    Some(match value.trim() {
        "1" | "fall" | "falloff" => ChordLineType::Fall,
        "2" | "doit" => ChordLineType::Doit,
        "3" | "plop" => ChordLineType::Plop,
        "4" | "scoop" => ChordLineType::Scoop,
        _ => return None,
    })
}

/// Style de trait à partir de son nom (`<lineStyle>`, `LineType`).
pub(crate) fn line_style(name: &str) -> LineStyle {
    match name.trim() {
        "dashed" => LineStyle::Dashed,
        "dotted" => LineStyle::Dotted,
        _ => LineStyle::Solid,
    }
}

/// Glissando à partir de `<subtype>` et du style de trait.
///
/// MuseScore 3 utilise `0` (droit) et `1` (ondulé) ; les fichiers 4.x
/// écrivent aussi `straight` et `wavy`.
pub(crate) fn glissando_type(subtype: Option<&str>, style: LineStyle) -> GlissandoType {
    match subtype.map(str::trim) {
        Some("1" | "wavy") => GlissandoType::Wavy,
        _ => GlissandoType::Straight(style),
    }
}

/// Ornement rangé par un fichier 4.x dans `<Articulation>`.
///
/// MuseScore 4 écrit certains ornements comme des articulations SMuFL
/// (`ornamentTurn`, `ornamentTrill`…) et d'autres dans `<Ornament>`.
pub(crate) fn ornament_from_articulation(articulation: &Articulation) -> Option<Ornament> {
    let ArticulationType::Other(name) = &articulation.kind else {
        return None;
    };
    // Noms d'articulation 2.x (`articulationNames2SymId206`,
    // `rw/read206/read206.cpp:615-642`) : `<subtype>trill</subtype>` y vaut
    // `SymId::ornamentTrill`, et de même pour les autres ornements.
    let name = legacy_ornament_name(name).unwrap_or(name);
    if !name.starts_with("ornament") {
        return None;
    }
    let mut ornament = Ornament::new(ornament_type(name));
    ornament.play = articulation.play;
    // MuseScore 4.7 écrit un ornement invisible comme visible (`Notations`
    // ne tient pas compte de `<visible>` pour les ornements).
    let _ = articulation.visible;
    ornament.placement = match articulation.anchor {
        ArticulationAnchor::Up => Some(Placement::Above),
        ArticulationAnchor::Down => Some(Placement::Below),
        ArticulationAnchor::Auto => None,
    };
    Some(ornament)
}

/// Nom SMuFL correspondant à un ancien nom d'articulation 2.x
/// (`articulationNames2SymId206`, `rw/read206/read206.cpp:615-642`).
fn legacy_ornament_name(name: &str) -> Option<&'static str> {
    Some(match name {
        "trill" => "ornamentTrill",
        "prall" => "ornamentShortTrill",
        "mordent" => "ornamentMordent",
        "turn" => "ornamentTurn",
        "reverseturn" => "ornamentTurnInverted",
        "tremblement" => "ornamentTremblement",
        "prallmordent" => "ornamentPrallMordent",
        "upprall" => "ornamentUpPrall",
        "upmordent" => "ornamentUpMordent",
        "downmordent" => "ornamentDownMordent",
        "pralldown" => "ornamentPrallDown",
        "prallup" => "ornamentPrallUp",
        "lineprall" => "ornamentLinePrall",
        "schleifer" => "ornamentPrecompSlide",
        _ => return None,
    })
}
