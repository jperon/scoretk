// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/types/types.h`, de `engraving/types/typesconv.cpp` et
// des tables de noms de `engraving/rw/` de MuseScore Studio, Copyright (C)
// MuseScore Limited and others, modifié (réécrit en Rust) en 2026.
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

//! Conversions du modèle vers les noms MuseScore.
//!
//! Miroir des tables de `scoretk_musescore_import::read` : les valeurs écrites sont exactement
//! celles que `TConv::toXml` produit dans MuseScore, afin qu'un fichier relu
//! redonne le même modèle. Les fonctions sont totales : une valeur inconnue
//! garde son nom MuseScore quand le modèle le porte (`Other`), sinon elle
//! retombe sur la valeur par défaut du lecteur.

use scoretk_core::model::{
    AccidentalType, ArpeggioType, ArticulationAnchor, ArticulationType, BarLineType, BeamMode,
    BreathType, ChordLineType, ClefType, DurationType, FermataType, FiguredBassContLine,
    FiguredBassModifier, GlissandoType, GraceType, HairpinType, HookType, KeyMode, LineStyle,
    LyricsSyllabic, MarkerType, NoteHeadGroup, NoteHeadType, OrnamentType, OttavaType,
    TextLineStyle, TimeSigType, TremoloBarType, TrillType,
};

/// Figure de durée (`durationType`).
pub fn duration_type(value: DurationType) -> &'static str {
    match value {
        DurationType::Long => "long",
        DurationType::Breve => "breve",
        DurationType::Whole => "whole",
        DurationType::Half => "half",
        DurationType::Quarter => "quarter",
        DurationType::Eighth => "eighth",
        DurationType::Sixteenth => "16th",
        DurationType::ThirtySecond => "32nd",
        DurationType::SixtyFourth => "64th",
        DurationType::OneHundredTwentyEighth => "128th",
        DurationType::TwoHundredFiftySixth => "256th",
        DurationType::FiveHundredTwelfth => "512th",
        DurationType::OneThousandTwentyFourth => "1024th",
        DurationType::Zero => "zero",
        DurationType::Measure => "measure",
        DurationType::Invalid => "invalid",
    }
}

/// Clef (`concertClefType`, `transposingClefType`).
pub fn clef_type(value: ClefType) -> &'static str {
    match value {
        ClefType::G => "G",
        ClefType::G8Vb => "G8vb",
        ClefType::G8Va => "G8va",
        ClefType::G15Mb => "G15mb",
        ClefType::G15Ma => "G15ma",
        ClefType::G1 => "G1",
        ClefType::C1 => "C1",
        ClefType::C2 => "C2",
        ClefType::C3 => "C3",
        ClefType::C4 => "C4",
        ClefType::C5 => "C5",
        ClefType::F => "F",
        ClefType::F8Vb => "F8vb",
        ClefType::F8Va => "F8va",
        ClefType::F15Mb => "F15mb",
        ClefType::F15Ma => "F15ma",
        ClefType::FBaritone => "F3",
        ClefType::FSubbass => "F5",
        ClefType::Perc => "PERC",
        ClefType::Perc2 => "PERC2",
        ClefType::Tab => "TAB",
        ClefType::Tab4 => "TAB4",
        ClefType::TabSerif => "TAB_SERIF",
        ClefType::Tab4Serif => "TAB4_SERIF",
        ClefType::Invalid => "G",
    }
}

/// Barre de mesure (`BarLine/subtype`).
pub fn bar_line_type(value: BarLineType) -> &'static str {
    match value {
        BarLineType::Normal => "normal",
        BarLineType::Double => "double",
        BarLineType::StartRepeat => "start-repeat",
        BarLineType::EndRepeat => "end-repeat",
        BarLineType::EndStartRepeat => "end-start-repeat",
        BarLineType::Broken => "broken",
        BarLineType::End => "end",
        BarLineType::Dotted => "dotted",
        BarLineType::DoubleDotted => "double-dotted",
        BarLineType::Dashed => "dashed",
        BarLineType::Short => "short",
        BarLineType::DoubleShort => "double-short",
        BarLineType::Tick => "tick",
    }
}

/// Mode d'armure (`KeySig/mode`).
pub fn key_mode(value: KeyMode) -> &'static str {
    match value {
        KeyMode::Major => "major",
        KeyMode::Minor => "minor",
        KeyMode::None => "none",
        KeyMode::Unknown => "unknown",
    }
}

/// Numéro de sous-type d'une indication de mesure.
pub fn time_sig_subtype(value: TimeSigType) -> i32 {
    match value {
        TimeSigType::Normal => 0,
        TimeSigType::FourFour => 1,
        TimeSigType::AllaBreve => 2,
        TimeSigType::CutBach => 3,
        TimeSigType::CutTriple => 4,
    }
}

/// Nom SMuFL d'une altération (`Accidental/subtype`).
pub fn accidental_type(value: AccidentalType) -> Option<String> {
    Some(
        match value {
            AccidentalType::None => return None,
            AccidentalType::Flat => "accidentalFlat",
            AccidentalType::Natural => "accidentalNatural",
            AccidentalType::Sharp => "accidentalSharp",
            AccidentalType::DoubleFlat => "accidentalDoubleFlat",
            AccidentalType::DoubleSharp => "accidentalDoubleSharp",
            AccidentalType::NaturalFlat => "accidentalNaturalFlat",
            AccidentalType::NaturalSharp => "accidentalNaturalSharp",
            AccidentalType::TripleFlat => "accidentalTripleFlat",
            AccidentalType::TripleSharp => "accidentalTripleSharp",
            AccidentalType::Other(_) => return None,
        }
        .to_owned(),
    )
}

/// Nom MuseScore d'un groupe de têtes (`Note/head`).
pub fn note_head(value: &NoteHeadGroup) -> Option<String> {
    Some(
        match value {
            NoteHeadGroup::Normal => "normal",
            NoteHeadGroup::Cross => "cross",
            NoteHeadGroup::Plus => "plus",
            NoteHeadGroup::XCircle => "xcircle",
            NoteHeadGroup::WithX => "withx",
            NoteHeadGroup::TriangleUp => "triangle-up",
            NoteHeadGroup::TriangleDown => "triangle-down",
            NoteHeadGroup::Slashed1 => "slashed1",
            NoteHeadGroup::Slashed2 => "slashed2",
            NoteHeadGroup::Diamond => "diamond",
            NoteHeadGroup::DiamondOld => "diamond-old",
            NoteHeadGroup::Circled => "circled",
            NoteHeadGroup::CircledLarge => "circled-large",
            NoteHeadGroup::LargeArrow => "large-arrow",
            NoteHeadGroup::BrevisAlt => "altbrevis",
            NoteHeadGroup::Slash => "slash",
            NoteHeadGroup::LargeDiamond => "large-diamond",
            NoteHeadGroup::Do => "do",
            NoteHeadGroup::Re => "re",
            NoteHeadGroup::Mi => "mi",
            NoteHeadGroup::Fa => "fa",
            NoteHeadGroup::Sol => "sol",
            NoteHeadGroup::La => "la",
            NoteHeadGroup::Ti => "ti",
            NoteHeadGroup::HeavyCross => "heavy-cross",
            NoteHeadGroup::HeavyCrossHat => "heavy-cross-hat",
            NoteHeadGroup::Other(name) => name.as_str(),
        }
        .to_owned(),
    )
}

/// Nom MuseScore d'un type de tête (`Note/headType`).
pub fn head_type(value: NoteHeadType) -> Option<&'static str> {
    Some(match value {
        NoteHeadType::Auto => "auto",
        NoteHeadType::Breve => "breve",
        NoteHeadType::Whole => "whole",
        NoteHeadType::Half => "half",
        NoteHeadType::Quarter => "quarter",
        NoteHeadType::Cross
        | NoteHeadType::Diamond
        | NoteHeadType::Triangle
        | NoteHeadType::Slash
        | NoteHeadType::Square
        | NoteHeadType::X
        | NoteHeadType::Other(_) => return None,
    })
}

/// Nom MuseScore d'un mode de ligature (`BeamMode`).
pub fn beam_mode(value: BeamMode) -> &'static str {
    match value {
        BeamMode::Auto => "auto",
        BeamMode::None => "none",
        BeamMode::Begin => "begin",
        BeamMode::Begin16 => "begin16",
        BeamMode::Begin32 => "begin32",
        BeamMode::Mid => "mid",
        BeamMode::End => "end",
        BeamMode::ForwardHook => "forward hook",
        BeamMode::BackwardHook => "backward hook",
    }
}

/// Nom de balise d'un accord d'agrément (`<appoggiatura/>`, …).
pub fn grace_tag(value: GraceType) -> &'static str {
    match value {
        GraceType::Appoggiatura => "appoggiatura",
        GraceType::Acciaccatura => "acciaccatura",
        GraceType::Grace4 => "grace4",
        GraceType::Grace8After => "grace8after",
        GraceType::Grace16 => "grace16",
        GraceType::Grace16After => "grace16after",
        GraceType::Grace32 => "grace32",
        GraceType::Grace32After => "grace32after",
    }
}

/// Syllabisation (`Lyrics/syllabic`) ; `None` pour la valeur par défaut.
pub fn syllabic(value: LyricsSyllabic) -> Option<&'static str> {
    match value {
        LyricsSyllabic::Single => None,
        LyricsSyllabic::Begin => Some("begin"),
        LyricsSyllabic::Middle => Some("middle"),
        LyricsSyllabic::End => Some("end"),
    }
}

/// Nom SMuFL d'une articulation, avec le suffixe d'ancre qui fixe son sens.
///
/// MuseScore relit `<subtype>` par `SymNames::symIdByName`
/// (`rw/read460/tread.cpp:1947-1957`) : un nom absent de la table
/// `s_symNames` (`types/symnames.cpp`) devient `noSym` et l'articulation
/// est perdue. L'écrivain C++ (`TWrite::writeProperties(const Articulation*)`,
/// `rw/write/twrite.cpp:711-714`) écrit `SymNames::nameForSymId(item->symId())`,
/// et `Articulation::setUp` (`dom/articulation.cpp:135-160`) bascule le
/// suffixe `Above`/`Below` du symbole : tout nom de la table qui existe sous
/// les deux formes y est donc toujours stocké avec son suffixe. Le sens du
/// glyphe est tiré du suffixe par le lecteur (`Articulation::up`), distinct
/// de l'ancre explicite `<anchor>`.
///
/// Les noms sans forme suffixée dans la table (`breathMarkComma`:798,
/// `caesura`:812, `stringsUpBow`:2777, `stringsDownBow`:2752,
/// `stringsHarmonic`:2759, `brassMuteOpen`:793, `brassMuteClosed`:791)
/// s'écrivent sans suffixe pour les deux sens : le nom ne peut pas porter
/// le sens, qui passe par `<anchor>`.
pub fn articulation(value: &ArticulationType, up: bool) -> String {
    let (base, paired) = match value {
        ArticulationType::Staccato => ("articStaccato", true),
        ArticulationType::Staccatissimo => ("articStaccatissimo", true),
        ArticulationType::Accent => ("articAccent", true),
        ArticulationType::Marcato => ("articMarcato", true),
        ArticulationType::Tenuto => ("articTenuto", true),
        // `articPortato` n'existe pas dans la table : le portato y est
        // `articTenutoStaccatoAbove`/`Below` (symnames.cpp:731-732), comme le
        // traduisent `Read206::articulationNames2SymId206` (« portato »,
        // rw/read206/read206.cpp:604) et `Articulation::symId2ArticulationName`
        // (dom/articulation.cpp). Attention : notre lecteur éclate ce nom
        // composé en staccato + tenuto (`splitArticulations`,
        // dom/articulation.cpp:735-752), sa représentation pivot du portato.
        ArticulationType::Portato => ("articTenutoStaccato", true),
        ArticulationType::SoftAccent => ("articSoftAccent", true),
        ArticulationType::SoftAccentStaccato => ("articSoftAccentStaccato", true),
        ArticulationType::SoftAccentTenuto => ("articSoftAccentTenuto", true),
        ArticulationType::SoftAccentTenutoStaccato => ("articSoftAccentTenutoStaccato", true),
        ArticulationType::Stress => ("articStress", true),
        ArticulationType::Unstress => ("articUnstress", true),
        ArticulationType::Spiccato => ("articStaccatissimoStroke", true),
        ArticulationType::Fermata => ("fermata", true),
        ArticulationType::FermataShort => ("fermataShort", true),
        ArticulationType::FermataLong => ("fermataLong", true),
        ArticulationType::FermataVeryShort => ("fermataVeryShort", true),
        ArticulationType::FermataVeryLong => ("fermataVeryLong", true),
        ArticulationType::BreathMark => ("breathMarkComma", false),
        ArticulationType::Caesura => ("caesura", false),
        ArticulationType::UpBow => ("stringsUpBow", false),
        ArticulationType::DownBow => ("stringsDownBow", false),
        ArticulationType::Harmonic => ("stringsHarmonic", false),
        ArticulationType::Open => ("brassMuteOpen", false),
        ArticulationType::Stopped => ("brassMuteClosed", false),
        ArticulationType::SnapPizzicato => ("pluckedSnapPizzicato", true),
        ArticulationType::Other(name) => return name.clone(),
    };
    if paired {
        format!("{base}{}", if up { "Above" } else { "Below" })
    } else {
        base.to_owned()
    }
}

/// Ancre explicite d'une articulation (`<anchor>` : 0 haut, 1 bas, 2 auto).
pub fn articulation_anchor(value: ArticulationAnchor) -> i32 {
    match value {
        ArticulationAnchor::Up => 0,
        ArticulationAnchor::Down => 1,
        ArticulationAnchor::Auto => 2,
    }
}

/// Nom SMuFL d'un point d'orgue (`Fermata/subtype`), avec son côté effectif.
///
/// `TWrite::write(const Fermata*)` (`rw/write/twrite.cpp:1353-1357`) écrit
/// `SymNames::nameForSymId(item->symId())`, que MuseScore relit par
/// `SymNames::symIdByName` : un nom absent de la table `s_symNames` est
/// perdu. `Fermata::setProperty(Pid::PLACEMENT)` (`dom/fermata.cpp:158-172`)
/// bascule le suffixe `Above`/`Below` du nom à chaque changement de
/// placement : le nom porte donc toujours le côté effectif
/// (`fermataAbove`:1069, `fermataBelow`:1070, `fermataLong`:1071-1072,
/// `fermataLongHenze`:1073-1074, `fermataShort`:1075-1076,
/// `fermataShortHenze`:1077-1078, `fermataVeryLong`:1079-1080,
/// `fermataVeryShort`:1081-1082). `curlewSign` (:928) n'a pas de forme
/// suffixée dans la table : il s'écrit sans suffixe pour les deux côtés,
/// comme dans `Fermata::fermataType` (`dom/fermata.cpp:264-285`).
pub fn fermata_type(value: FermataType, below: bool) -> String {
    let (base, paired) = match value {
        FermataType::Normal => ("fermata", true),
        FermataType::Short => ("fermataShort", true),
        FermataType::Long => ("fermataLong", true),
        FermataType::VeryShort => ("fermataVeryShort", true),
        FermataType::VeryLong => ("fermataVeryLong", true),
        FermataType::LongHenze => ("fermataLongHenze", true),
        FermataType::ShortHenze => ("fermataShortHenze", true),
        FermataType::Curlew => ("curlewSign", false),
    };
    if paired {
        format!("{base}{}", if below { "Below" } else { "Above" })
    } else {
        base.to_owned()
    }
}

/// Nom SMuFL d'un ornement (`Ornament/subtype`).
pub fn ornament_type(value: &OrnamentType) -> String {
    match value {
        OrnamentType::TrillMark => "ornamentTrill",
        OrnamentType::Turn => "ornamentTurn",
        OrnamentType::InvertedTurn => "ornamentTurnInverted",
        OrnamentType::TurnSlash => "ornamentTurnSlash",
        OrnamentType::VerticalTurn => "ornamentTurnUp",
        OrnamentType::InvertedVerticalTurn => "ornamentTurnUpS",
        OrnamentType::Mordent => "ornamentMordent",
        OrnamentType::InvertedMordent => "ornamentShortTrill",
        OrnamentType::InvertedMordentLong => "ornamentTremblement",
        OrnamentType::MordentLong => "ornamentPrallMordent",
        OrnamentType::InvertedMordentLongApproachBelow => "ornamentUpPrall",
        OrnamentType::InvertedMordentLongApproachAbove => "ornamentLinePrall",
        OrnamentType::MordentLongApproachBelow => "ornamentUpMordent",
        OrnamentType::MordentLongApproachAbove => "ornamentDownMordent",
        OrnamentType::InvertedMordentLongDepartureBelow => "ornamentPrallDown",
        OrnamentType::InvertedMordentLongDepartureAbove => "ornamentPrallUp",
        OrnamentType::Haydn => "ornamentHaydn",
        OrnamentType::Schleifer => "ornamentPrecompSlide",
        OrnamentType::Other(name) => return name.clone(),
    }
    .to_owned()
}

/// Sub-type d'un trille (`Trill/subtype`).
pub fn trill_type(value: TrillType) -> &'static str {
    match value {
        TrillType::TrillLine => "trill",
        TrillType::PureLine => "pure",
        TrillType::UpperPrallLine => "upprall",
        TrillType::PrallPrallLine => "prallprall",
        TrillType::DownPrallLine => "downprall",
    }
}

/// Figure d'un trémolo (`r8`/`c8`), à partir du nombre de barres.
pub fn tremolo_figure(count: u8) -> Option<&'static str> {
    Some(match count {
        1 => "8",
        2 => "16",
        3 => "32",
        4 => "64",
        5 => "128",
        6 => "256",
        _ => return None,
    })
}

/// Valeur numérique d'un arpège (`Arpeggio/subtype`).
pub fn arpeggio_type(value: ArpeggioType) -> &'static str {
    match value {
        ArpeggioType::Normal => "0",
        ArpeggioType::Up => "1",
        ArpeggioType::Down => "2",
        ArpeggioType::Bracket => "3",
    }
}

/// Valeur numérique d'une ligne d'accord (`ChordLine/subtype`).
pub fn chord_line_type(value: ChordLineType) -> &'static str {
    match value {
        ChordLineType::Fall => "1",
        ChordLineType::Doit => "2",
        ChordLineType::Plop => "3",
        ChordLineType::Scoop => "4",
    }
}

/// Nom d'un style de trait (`lineStyle`).
pub fn line_style(value: LineStyle) -> &'static str {
    match value {
        LineStyle::Solid => "solid",
        LineStyle::Dashed => "dashed",
        LineStyle::Dotted => "dotted",
    }
}

/// Sous-type d'un glissando (`0` droit, `1` ondulé).
pub fn glissando_type(value: GlissandoType) -> &'static str {
    match value {
        GlissandoType::Straight(_) => "0",
        GlissandoType::Wavy => "1",
    }
}

/// Libellé d'un marqueur de reprise (`<label>`).
pub fn marker_label(value: MarkerType) -> &'static str {
    match value {
        MarkerType::Segno => "segno",
        MarkerType::VarSegno => "varsegno",
        MarkerType::Coda => "codab",
        MarkerType::VarCoda => "varcoda",
        MarkerType::Codetta => "codetta",
        MarkerType::Fine => "fine",
        MarkerType::ToCoda => "coda",
        MarkerType::ToCodaSym => "codasym",
        MarkerType::DaCoda => "dacoda",
        MarkerType::DaDoubleCoda => "dadblcoda",
        MarkerType::User => "",
    }
}

/// Symbole d'une respiration (`Breath/symbol`), `None` pour la virgule.
///
/// Les noms sont ceux de `SymNames` (`engraving/types/symnames.cpp:798-822`),
/// écrits par `TWrite::write(const Breath*)` via la propriété `Pid::SYMBOL`
/// (`rw/write/twrite.cpp:1043-1052`). La virgule est la valeur par défaut :
/// elle n'est pas écrite.
pub fn breath_symbol(value: BreathType) -> Option<&'static str> {
    match value {
        BreathType::Comma => None,
        BreathType::Caesura => Some("caesura"),
        BreathType::CaesuraCurved => Some("caesuraCurved"),
        BreathType::CaesuraShort => Some("caesuraShort"),
        BreathType::CaesuraThick => Some("caesuraThick"),
        BreathType::CaesuraSingle => Some("caesuraSingleStroke"),
        BreathType::Tick => Some("breathMarkTick"),
        BreathType::Upbow => Some("breathMarkUpbow"),
        BreathType::Salzedo => Some("breathMarkSalzedo"),
    }
}

/// Sous-type d'un soufflet (`<HairPin><subtype>`).
///
/// `0` crescendo dessiné, `1` diminuendo dessiné, `2` crescendo en trait,
/// `3` diminuendo en trait (`TRead::read(Hairpin*)`).
pub fn hairpin_subtype(kind: HairpinType, line: bool) -> i32 {
    match (kind, line) {
        (HairpinType::Crescendo, false) => 0,
        (HairpinType::Diminuendo, false) => 1,
        (HairpinType::Crescendo, true) => 2,
        (HairpinType::Diminuendo, true) => 3,
    }
}

/// Sous-type d'une ottava (`<Ottava><subtype>`).
pub fn ottava_subtype(value: OttavaType) -> &'static str {
    match value {
        OttavaType::OctaveUp => "8va",
        OttavaType::OctaveDown => "8vb",
        OttavaType::FifteenthUp => "15ma",
        OttavaType::FifteenthDown => "15mb",
    }
}

/// Valeur numérique d'un crochet (`beginHookType`, `endHookType`).
pub fn hook_type(value: HookType) -> i32 {
    match value {
        HookType::None => 0,
        HookType::Hook90 => 1,
        HookType::Hook90T => 2,
        HookType::Arrow => 3,
        HookType::ArrowFilled => 4,
    }
}

/// Valeur numérique d'un style de trait de ligne de texte (`lineStyle`).
pub fn text_line_style(value: TextLineStyle) -> i32 {
    match value {
        TextLineStyle::Solid => 0,
        TextLineStyle::Dashed => 1,
        TextLineStyle::Dotted => 2,
    }
}

/// Valeur numérique d'un modificateur de chiffrage (`prefix`/`suffix`).
pub fn figured_bass_modifier(value: FiguredBassModifier) -> i32 {
    match value {
        FiguredBassModifier::None => 0,
        FiguredBassModifier::DoubleFlat => 1,
        FiguredBassModifier::Flat => 2,
        FiguredBassModifier::Natural => 3,
        FiguredBassModifier::Sharp => 4,
        FiguredBassModifier::DoubleSharp => 5,
        FiguredBassModifier::Cross => 6,
        FiguredBassModifier::Backslash => 7,
        FiguredBassModifier::Slash => 8,
    }
}

/// Valeur numérique d'un trait de prolongation de chiffrage.
pub fn figured_bass_cont_line(value: FiguredBassContLine) -> i32 {
    match value {
        FiguredBassContLine::None => 0,
        FiguredBassContLine::Simple => 1,
        FiguredBassContLine::Extended => 2,
    }
}

/// Valeur numérique d'un type de barre de vibrato (`<TremoloBar><type>`).
pub fn tremolo_bar_type(value: TremoloBarType) -> i32 {
    match value {
        TremoloBarType::Dip => 0,
        TremoloBarType::Dive => 1,
        TremoloBarType::ReleaseUp => 2,
        TremoloBarType::InvertedDip => 3,
        TremoloBarType::Return => 4,
        TremoloBarType::ReleaseDown => 5,
        TremoloBarType::Custom => 6,
    }
}
