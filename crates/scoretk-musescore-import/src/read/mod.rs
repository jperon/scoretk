// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rw/rwregister.cpp` de MuseScore Studio, Copyright (C)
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

//! Lecture d'un `.mscx` vers le [modèle de partition](scoretk_core::model::Score).
//!
//! Le point d'entrée unique est [`read_score`] : il détecte la version du
//! fichier et la répartit vers le lecteur correspondant, exactement comme
//! `RWRegister::reader` (`engraving/rw/rwregister.cpp`) :
//!
//! | Version | Lecteur |
//! | --- | --- |
//! | 4.00 – 5.00 | `read4xx` (portage de `read400`, `read410`, `read460`, `read500`) |
//! | 3.00 – 3.99 | `read302` (portage de `read302`) |
//! | 1.15 – 2.07 | `read206` (portage de `read206`) |
//!
//! Comme `RWRegister::reader` (`rw/rwregister.cpp:45-49`), les versions
//! `<= 114` restent sans lecteur porté et renvoient
//! [`Error::UnsupportedVersion`](crate::Error::UnsupportedVersion).

/// Catalogue d'instruments de MuseScore, pour les fichiers 3.x sans
/// identifiant MusicXML.
pub(crate) mod instruments;

/// Lecteur des partitions MuseScore 1.15 à 2.07 (portage de `read206`).
pub mod read206;
/// Lecteur des partitions MuseScore 3.00 à 3.99 (portage de `read302`).
pub mod read302;
/// Lecteur des partitions MuseScore 4.00 à 5.00 (portage de `read4xx`).
pub mod read4xx;

mod expression_compat;
mod measure_repeat;
mod notation_names;

use quick_xml::events::Event;

use crate::container::MsczContainer;
use crate::{Error, Result};
use scoretk_core::model::{Hairpin, HairpinPositions, HairpinType, Measure, Placement, Score};

/// Reprend du `<Style>` séparé d'un `.mscz` les valeurs que le pivot ne peut
/// pas déduire du `.mscx`.
///
/// `MscLoader::read` (`rw/mscloader.cpp:86-94`) appelle
/// `MscReader::readStyleFile()` (`infrastructure/mscreader.cpp:127-132`) et
/// `masterScore->style().read(&buf)` *avant* de lire la partition : le style
/// inline du `.mscx` l'emporte ensuite. Comme le lecteur lit déjà le style
/// inline, on ne reprend ici que `createMultiMeasureRests` (`styledef.cpp:571`),
/// `smallStaffMag` et `minEmptyMeasures` — les valeurs nécessaires à la
/// reconstruction des multi-repos (`measurelayout.cpp:849-902`) — afin de ne
/// pas écraser les autres réglages.
fn apply_style_file(score: &mut Score, mss: &[u8]) -> Result<()> {
    let mut reader = quick_xml::Reader::from_reader(mss);
    reader.config_mut().trim_text(true);
    let mut in_style = false;
    let mut in_flag = false;
    let mut in_style_name = String::new();
    loop {
        match reader.read_event()? {
            Event::Start(element) => {
                let local = element.name();
                match local.as_ref() {
                    "Style" => in_style = true,
                    "createMultiMeasureRests" if in_style => {
                        in_flag = true;
                        in_style_name = "createMultiMeasureRests".to_owned();
                    }
                    "smallStaffMag" if in_style => {
                        in_flag = true;
                        in_style_name = "smallStaffMag".to_owned();
                    }
                    "minEmptyMeasures" if in_style => {
                        in_flag = true;
                        in_style_name = "minEmptyMeasures".to_owned();
                    }
                    _ => {}
                }
            }
            Event::Text(value) if in_flag => {
                if in_style_name == "createMultiMeasureRests" {
                    score.engraving.style.create_multi_measure_rests = value.as_ref().trim() == "1";
                } else if in_style_name == "smallStaffMag" {
                    if let Ok(mag) = value.as_ref().trim().parse::<f64>() {
                        score.engraving.style.small_staff_mag = mag;
                    }
                } else if in_style_name == "minEmptyMeasures" {
                    if let Ok(count) = value.as_ref().trim().parse::<usize>() {
                        score.engraving.style.min_empty_measures = count.max(1);
                    }
                }
            }
            Event::End(element) => match element.name().as_ref() {
                "Style" => in_style = false,
                "createMultiMeasureRests" | "smallStaffMag" | "minEmptyMeasures" => in_flag = false,
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(())
}

/// Mesure de départ du groupe de silences multi-mesures qui couvre `target`.
///
/// Le modèle porte le compteur du groupe sur sa première mesure
/// (`Measure::multi_measure_rest`) : un texte de cadre placé sous une mesure
/// couverte par le groupe appartient en réalité à la mesure qui remplace le
/// groupe (`findTextFramesToWriteAsWordsBelow` et `coveringMMRestOrThis`).
pub(crate) fn mmrest_group_start(measures: &[Measure], target: usize) -> usize {
    for (index, measure) in measures.iter().enumerate().take(target) {
        if let Some(count) = measure.multi_measure_rest {
            if target < index + usize::from(count) {
                return index;
            }
        }
    }
    target
}

/// Lit un conteneur `.mscz` ou un `.mscx` nu et renvoie la partition.
///
/// La version est lue dans l'attribut `version` de `<museScore>`, jamais dans
/// `<programVersion>`.
pub fn read_score(container: &MsczContainer) -> Result<Score> {
    let version = container.version()?;
    let mut score = match version.as_u32() {
        400..=500 => {
            read4xx::read_with_style(container.main_mscx(), version, container.style_mss())?
        }
        300..=399 => read302::read(container.main_mscx(), version)?,
        115..=207 => read206::read(container.main_mscx(), version)?,
        _ => return Err(Error::UnsupportedVersion(version)),
    };
    // 4.x reads `score_style.mss` inside `read_with_style`, before the inline
    // style; applying it here would override inline values. The compat
    // readers of 3.x still need the three fields below.
    if version.as_u32() < 400 {
        if let Some(mss) = container.style_mss() {
            apply_style_file(&mut score, mss)?;
        }
    }
    // The hairpins keep the height of the version that wrote the file.
    score.engraving.style.hairpin_positions = HairpinPositions::for_msc_version(version.as_u32());
    // MuseScore 4.7.4 fixes the direction of the dynamics and hairpins of a
    // file older than 4.40 when reading it (measured with `mscore`, changing
    // only the version): the vocal rule never moves them, even with the style
    // value set. Explicit placements are kept.
    if version.as_u32() < 440 {
        score.engraving.style.dynamics_above_vocal_staves = false;
    }
    // `Measure::checkMeasure` est appelé juste après la lecture de chaque
    // mesure par MuseScore ; les silences « gap » qui en résultent font
    // avancer le curseur d'export (`<forward>`/`<backup>`).
    scoretk_core::gap_rests::fill(&mut score);
    Ok(score)
}

/// Text of a hairpin whose source has no `<beginText>`: the style default of
/// a line hairpin (`Hairpin::propertyDefault`, `dom/hairpin.cpp`); a drawn
/// wedge has none.
pub(crate) fn default_hairpin_text(kind: HairpinType, line: bool) -> String {
    if line {
        Hairpin::line_text(kind, false).to_owned()
    } else {
        String::new()
    }
}

/// Applies the `<placement>` or `<direction>` of a hairpin. `TRead::readProperty`
/// turns the former into the `DIRECTION` property
/// (`rw/read400/tread.cpp:323-327`), so both set the same side and the element
/// read last wins; `auto` leaves the side to the staff. The one inside
/// `<Segment>` belongs to the segment, which layout overrides.
pub(crate) fn set_hairpin_side(hairpin: &mut Hairpin, value: &str) {
    let placement = match value {
        "above" | "up" => Placement::Above,
        "below" | "down" => Placement::Below,
        _ => return,
    };
    hairpin.placement = placement;
    hairpin.explicit_placement = true;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn container(version: &str) -> MsczContainer {
        let xml = format!(
            r#"<museScore version="{version}"><Score><Division>480</Division></Score></museScore>"#
        );
        MsczContainer::from_bytes(xml.as_bytes()).expect("conteneur .mscx nu")
    }

    #[test]
    fn repartit_selon_la_version() {
        for version in ["4.00", "4.10", "4.60", "5.00"] {
            assert!(
                read_score(&container(version)).is_ok(),
                "version {version} lue par le lecteur 4.x"
            );
        }
    }

    #[test]
    fn refuse_les_versions_non_prises_en_charge() {
        for version in ["1.14", "5.01", "6.00"] {
            let error = read_score(&container(version)).unwrap_err();
            assert!(
                matches!(error, Error::UnsupportedVersion(_)),
                "version {version} : {error}"
            );
        }

        assert!(
            read_score(&container("3.02")).is_ok(),
            "version 3.02 lue par le lecteur 3.x"
        );
    }

    #[test]
    fn lit_les_versions_2() {
        for version in ["2.06", "2.07"] {
            assert!(
                read_score(&container(version)).is_ok(),
                "version {version} lue par le lecteur 2.x"
            );
        }
    }

    #[test]
    fn accepte_les_versions_3_et_4() {
        for version in ["3.02", "4.00"] {
            assert!(
                read_score(&container(version)).is_ok(),
                "version {version} lue"
            );
        }
    }

    #[test]
    fn the_style_file_is_read_before_the_inline_style() {
        use crate::container::MscVersion;

        let mscx =
            br#"<museScore version="4.70"><Score><Division>480</Division></Score></museScore>"#;
        let mss = br#"<museScore version="4.70"><Style><spatium>1.3</spatium><enableVerticalSpread>0</enableVerticalSpread><staffDistance>6.5</staffDistance></Style></museScore>"#;
        let score = read4xx::read_with_style(mscx, MscVersion::from_raw(470), Some(mss))
            .expect("style file");
        assert!((score.engraving.style.spatium_mm - 1.3).abs() < 1e-9);
        assert!(!score.engraving.style.enable_vertical_spread);
        assert!((score.engraving.style.staff_distance_sp - 6.5).abs() < 1e-9);

        let inline = br#"<museScore version="4.70"><Score><Style><spatium>2</spatium></Style><Division>480</Division></Score></museScore>"#;
        let score = read4xx::read_with_style(inline, MscVersion::from_raw(470), Some(mss))
            .expect("inline override");
        assert!((score.engraving.style.spatium_mm - 2.0).abs() < 1e-9);
        assert!(!score.engraving.style.enable_vertical_spread);
    }

    fn style_of(version: &str, style: &str) -> scoretk_core::model::StyleSettings {
        let xml = format!(
            r#"<museScore version="{version}"><Score><Style>{style}</Style><Division>480</Division></Score></museScore>"#
        );
        let container = MsczContainer::from_bytes(xml.as_bytes()).expect("conteneur .mscx nu");
        read_score(&container).expect("score").engraving.style
    }

    #[test]
    fn legacy_files_take_the_defaults_of_their_version() {
        for version in ["2.06", "3.01", "3.02"] {
            assert!(!style_of(version, "").enable_vertical_spread, "{version}");
        }
        assert!(style_of("4.00", "").enable_vertical_spread);
        assert_eq!(style_of("2.06", "").bar_note_distance_sp, 1.2);
        assert_eq!(style_of("3.01", "").bar_note_distance_sp, 1.0);
        assert_eq!(style_of("3.02", "").bar_note_distance_sp, 1.3);
        for (version, above, below) in [
            ("3.01", -3.0, 4.0),
            ("3.02", -1.5, 2.5),
            ("4.00", -1.0, 2.0),
        ] {
            let style = style_of(version, "");
            assert_eq!(style.dynamics_pos_above_sp, above, "{version}");
            assert_eq!(style.dynamics_pos_below_sp, below, "{version}");
        }
    }

    #[test]
    fn a_value_of_the_file_wins_over_the_version_default() {
        let style = style_of(
            "3.01",
            r#"<enableVerticalSpread>1</enableVerticalSpread><lyricsPosBelow x="0" y="2.5"/><dynamicsPosAbove x="0" y="-2"/>"#,
        );
        assert_eq!(style.dynamics_pos_above_sp, -2.0);
        assert!(style.enable_vertical_spread);
        assert_eq!(style.lyrics_pos_below_sp, 2.5);
    }

    #[test]
    fn style_elements_of_2x() {
        let style = style_of(
            "2.06",
            "<lyricsDistance>2.5</lyricsDistance>\
             <lyricsMinBottomDistance>4</lyricsMinBottomDistance>\
             <page-layout><page-height>1584</page-height><page-width>1224</page-width>\
             <page-margins type=\"both\"><left-margin>72</left-margin>\
             <right-margin>36</right-margin><top-margin>144</top-margin>\
             <bottom-margin>288</bottom-margin></page-margins></page-layout>",
        );
        assert_eq!(style.lyrics_pos_below_sp, 2.5);
        assert_eq!(style.lyrics_min_bottom_distance_sp, 2.0);
        assert_eq!(style.page_width_in, 8.5);
        assert_eq!(style.page_height_in, 11.0);
        assert_eq!(style.page_odd_left_margin_in, 0.5);
        assert_eq!(style.page_even_right_margin_in, 0.25);
        assert_eq!(style.page_odd_top_margin_in, 1.0);
        assert_eq!(style.page_odd_bottom_margin_in, 2.0);
        assert_eq!(style.page_printable_width_in, 7.75);
    }
}
