// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/types/types.h` (`MeasureNumberMode`, `AlignH`,
// `MeasureNumberPlacement`), `engraving/types/typesconv.cpp:3382-3397` et
// `engraving/dom/measure.cpp:615-625` de MuseScore Studio, Copyright (C)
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

//! Réglages des numéros de mesure (`measureNumberMode` de la mesure et
//! `measureNumberPlacementMode` du style).

/// Mode propre à une mesure (`MeasureNumberMode`, `engraving/dom/measure.h:69`,
/// lu dans `<measureNumberMode>` par `rw/read460/measureread.cpp:122-123`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MeasureNumberMode {
    #[default]
    Auto,
    Show,
    Hide,
}

impl MeasureNumberMode {
    /// Valeur entière écrite dans `<measureNumberMode>` (`measure.cpp:2890`,
    /// `rw/write/measurewrite.cpp:70`).
    pub fn as_int(self) -> i32 {
        match self {
            Self::Auto => 0,
            Self::Show => 1,
            Self::Hide => 2,
        }
    }

    /// `MeasureNumberMode(e.readInt())` (`read460/measureread.cpp:123`).
    pub fn from_int(value: i32) -> Self {
        match value {
            1 => Self::Show,
            2 => Self::Hide,
            _ => Self::Auto,
        }
    }
}

/// `MeasureNumberPlacement` (`engraving/types/types.h:437-442`,
/// `style/styledef.cpp:471`, noms XML `types/typesconv.cpp:3383-3386`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MeasureNumberPlacement {
    #[default]
    AboveSystem,
    BelowSystem,
    OnSystemObjectStaves,
    OnAllStaves,
}

impl MeasureNumberPlacement {
    /// Nom XML du style (`TConv::toXml`, `types/typesconv.cpp:3383-3386`).
    pub fn xml_name(self) -> &'static str {
        match self {
            Self::AboveSystem => "above-system",
            Self::BelowSystem => "below-system",
            Self::OnSystemObjectStaves => "on-so-staves",
            Self::OnAllStaves => "on-all-staves",
        }
    }

    /// Lit une valeur de `<measureNumberPlacementMode>`
    /// (`TConv::fromXml`, `style/style.cpp:236`).
    pub fn from_xml(value: &str) -> Option<Self> {
        match value.trim() {
            "above-system" => Some(Self::AboveSystem),
            "below-system" => Some(Self::BelowSystem),
            "on-so-staves" => Some(Self::OnSystemObjectStaves),
            "on-all-staves" => Some(Self::OnAllStaves),
            _ => None,
        }
    }
}

/// `AlignH` (`engraving/types/types.h:274-280`, noms XML
/// `types/typesconv.cpp:661-665`), employé par `measureNumberHPlacement`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AlignH {
    #[default]
    Left,
    Right,
    HCenter,
    Justify,
}

impl AlignH {
    /// Nom XML (`TConv::toXml(AlignH)`, `types/typesconv.cpp:685-688`).
    pub fn xml_name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::HCenter => "center",
            Self::Justify => "justify",
        }
    }

    /// Première composante d'un style `Align` (`center,baseline`,
    /// `left,baseline` ; `TConv::fromXml(const AsciiStringView&)`,
    /// `types/typesconv.cpp:705-716`).
    pub fn from_align_value(value: &str) -> Option<Self> {
        match value.split(',').next()?.trim() {
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            "center" => Some(Self::HCenter),
            "justify" => Some(Self::Justify),
            _ => None,
        }
    }

    /// `TConv::fromXml(AlignH)` (`types/typesconv.cpp:675-678`). Les fichiers
    /// antérieurs à 4.6 écrivaient `PlacementH` en entier (0 gauche, 1 centre,
    /// 2 droite) : `style/style.cpp:601-607`.
    pub fn from_style_value(value: &str) -> Option<(Self, bool)> {
        match value.trim() {
            "left" => Some((Self::Left, false)),
            "right" => Some((Self::Right, false)),
            "center" => Some((Self::HCenter, false)),
            "justify" => Some((Self::Justify, false)),
            // `PlacementH::LEFT/CENTER/RIGHT` (`types/types.h:313-315`).
            "0" => Some((Self::Left, true)),
            "1" => Some((Self::HCenter, true)),
            "2" => Some((Self::Right, true)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::annotation::Placement;
    use super::super::style::StyleSettings;
    use super::*;

    #[test]
    fn xml_names_and_modes_follow_musescore() {
        assert_eq!(
            MeasureNumberPlacement::from_xml("on-all-staves"),
            Some(MeasureNumberPlacement::OnAllStaves)
        );
        assert_eq!(
            MeasureNumberPlacement::OnAllStaves.xml_name(),
            "on-all-staves"
        );
        assert_eq!(MeasureNumberMode::from_int(1), MeasureNumberMode::Show);
        assert_eq!(MeasureNumberMode::Hide.as_int(), 2);
        assert_eq!(
            AlignH::from_style_value("center"),
            Some((AlignH::HCenter, false))
        );
        assert_eq!(AlignH::from_style_value("1"), Some((AlignH::HCenter, true)));
        assert_eq!(
            AlignH::from_align_value("center,baseline"),
            Some(AlignH::HCenter)
        );
        assert_eq!(
            AlignH::from_align_value("left,baseline"),
            Some(AlignH::Left)
        );
    }

    #[test]
    fn style_reads_measure_number_keys() {
        let mut style = StyleSettings::default();
        style.set_value("showMeasureNumber", "0");
        style.set_value("showMeasureNumberOne", "1");
        style.set_value("measureNumberInterval", "1");
        style.set_value("measureNumberSystem", "0");
        style.set_value("measureNumberPlacementMode", "below-system");
        style.set_value("measureNumberHPlacement", "center");
        style.set_value("measureNumberVPlacement", "1");
        style.set_value("measureNumberAlignToBarline", "0");
        style.set_value("measureNumberPosAbove", "0,-3");
        style.set_value("measureNumberPosBelow", "0,4");
        assert!(!style.show_measure_number);
        assert!(style.show_measure_number_one);
        assert_eq!(style.measure_number_interval, 1);
        assert!(!style.measure_number_system);
        assert_eq!(
            style.measure_number_placement_mode,
            MeasureNumberPlacement::BelowSystem
        );
        assert_eq!(style.measure_number_h_placement, AlignH::HCenter);
        assert_eq!(style.measure_number_v_placement, Placement::Below);
        assert!(!style.measure_number_align_to_barline);
        assert_eq!(style.measure_number_pos_above_sp, -3.0);
        assert_eq!(style.measure_number_pos_below_sp, 4.0);
    }
}
