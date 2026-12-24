// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage partiel de `importexport/musicxml/internal/musicxmlwriter.cpp` et
// `importexport/musicxml/internal/mxlwriter.cpp` de MuseScore Studio,
// Copyright (C) MuseScore Limited and others, modifié (réécrit en Rust) en
// 2026 : aiguillage de l'écriture MusicXML et `.mxl`, et, pour la lecture,
// `importexport/musicxml/internal/import/importmusicxml.cpp`
// (`importCompressedMusicXml`).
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

//! **scoretk** : façade de conversion de partitions.
//!
//! Le modèle de partition de `scoretk_core` est le pivot commun : chaque format
//! fournit un lecteur vers ce modèle ([`read`]) et un écrivain depuis ce
//! modèle ([`write`]), ce qui évite des convertisseurs N×N. La bibliothèque
//! reste portable : aucun accès au disque, aucun thread, aucune horloge ; tout
//! passe par des octets en mémoire et elle compile pour
//! `wasm32-unknown-unknown`.
//!
//! # Formats
//!
//! [`Format`] énumère les huit formats visés. La reconnaissance se fait par
//! extension ([`Format::from_extension`], [`Format::from_path`]) ou par le
//! contenu ([`Format::detect`]). Chaque sens a sa feature, qui branche
//! exactement un crate (`docs/agents/scoretk.md` § 3) :
//!
//! | Format | Lecture | Écriture |
//! | --- | --- | --- |
//! | MuseScore `.mscz` / `.mscx` | `musescore-import` | `musescore-export` |
//! | MusicXML `.musicxml` / `.xml` | `musicxml-import` | `musicxml-export` |
//! | MusicXML `.mxl` | `musicxml-import` | `musicxml-export` |
//! | MEI `.mei` | `mei-import` | `mei-export` |
//! | LilyPond `.ly` | `lilypond-import` | `lilypond-export` |
//! | ABC `.abc` | `abc-import` | `abc-export` |
//! | MIDI | `midi-import` | `midi-export` |
//! | GABC `.gabc` | `gabc-import` | `gabc-export` |
//!
//! Les douze features sont actives par défaut. Un format dont la feature du sens
//! demandé est désactivée renvoie [`Error::FormatNonPrisEnCharge`] : la façade
//! ne produit jamais de sortie vide ni de conversion silencieusement partielle.
//!
//! # Exemple
//!
//! ```
//! use scoretk::{read, write, Format, Options};
//!
//! let mscx = br#"<museScore version="4.60">
//!   <Score>
//!     <Division>480</Division>
//!     <Part id="1">
//!       <Staff><StaffType group="pitched"><name>stdNormal</name></StaffType></Staff>
//!       <Instrument id="piano">
//!         <InstrumentLabel><longName>Piano</longName></InstrumentLabel>
//!         <instrumentId>keyboard.piano</instrumentId>
//!       </Instrument>
//!     </Part>
//!     <Staff>
//!       <Measure>
//!         <voice>
//!           <TimeSig><sigN>4</sigN><sigD>4</sigD></TimeSig>
//!           <Chord>
//!             <durationType>whole</durationType>
//!             <Note><pitch>60</pitch><tpc>14</tpc></Note>
//!           </Chord>
//!         </voice>
//!       </Measure>
//!     </Staff>
//!   </Score>
//! </museScore>"#;
//!
//! let score = read(mscx, Format::Mscx)?;
//! let musicxml = write(&score, Format::MusicXml, &Options::default())?;
//! assert!(String::from_utf8(musicxml)?.contains("<score-partwise"));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

#[cfg(feature = "musicxml-export")]
mod convert;
mod error;
mod format;
mod formats;
mod hooks;
mod options;
#[cfg(feature = "engrave")]
mod title;

#[cfg(feature = "musicxml-export")]
pub use convert::{convert, convert_with_report, ConvertOptions, OutputFormat};
pub use error::Error;
pub use format::{Format, Sens};
pub use formats::{formats, FormatInfo};
pub use options::{MidiOptions, Options};
pub use scoretk_core::model;
pub use scoretk_core::model::Score;
#[cfg(feature = "engrave")]
pub use scoretk_engrave::{
    omitted_elements,
    options::{PageUnits, VEROVIO_DEFAULT_SCALE_PERCENT, VEROVIO_LYRIC_SIZE},
    EngraveOptions, Engraver, MeasureRange,
};
#[cfg(feature = "lilypond-import")]
pub use scoretk_lilypond_import::{LyReadOptions, ScoreCandidate, ScoreCandidates};
#[cfg(feature = "engrave")]
pub use scoretk_render_svg::{SvgOptions, SystemSvg, TitleSvg};
#[cfg(feature = "engrave")]
pub use title::engrave_title_svg;

/// Types de la carte des temps, réexportés pour les consommateurs de
/// [`write_playback`] (wasm, CLI) sans dépendre directement de
/// `scoretk-midi-export`.
#[cfg(feature = "midi-export")]
pub use scoretk_midi_export::{MeasureSync, NoteSync, PauseSync, TempoChange, Timemap};
/// Options d'import MIDI (`MidiOperations`), réexportées pour la CLI et les
/// oracles qui reproduisent une configuration de MuseScore
/// (`simplifyDurations`, `maxVoiceCount`).
#[cfg(feature = "midi-import")]
pub use scoretk_midi_import::{ImportOptions as MidiImportOptions, QuantValue, VoiceCount};
#[cfg(feature = "musescore-import")]
pub use scoretk_musescore_import::{detect_version, MscVersion, MsczContainer};
#[cfg(feature = "musicxml-export")]
pub use scoretk_musicxml_export::{
    export_musicxml, export_musicxml_with, ExportOptions, DEFAULT_ENCODING_DATE, DEFAULT_SOFTWARE,
};

/// Résultat de la façade.
pub type Result<T> = std::result::Result<T, Error>;

/// Résultat de [`write_playback`] : MusicXML identifié, MIDI et carte des temps.
///
/// Le MusicXML est exporté avec `ExportOptions::stable_ids` forcé : ses
/// attributs `id`/`xml:id` de mesure et de note sont exactement les
/// identifiants `NoteSync::xml_id` et `MeasureSync::xml_id` de la carte des
/// temps.
#[cfg(all(feature = "midi-export", feature = "musicxml-export"))]
#[derive(Debug, Clone, PartialEq)]
pub struct PlaybackOutput {
    /// MusicXML partwise, avec identifiants stables (`id` et `xml:id`).
    pub musicxml: Vec<u8>,
    /// Standard MIDI File format 1.
    pub midi: Vec<u8>,
    /// Carte des temps du même rendu MIDI.
    pub timemap: scoretk_midi_export::Timemap,
}

/// Lit un fichier en mémoire et renvoie le modèle pivot.
///
/// Chaque format passe par le crate de son sens, branché par la feature
/// `<format>-import` (`docs/agents/scoretk.md` § 3) ; sans elle, [`read`]
/// renvoie [`Error::FormatNonPrisEnCharge`].
pub fn read(bytes: &[u8], format: Format) -> Result<Score> {
    read_with_report(bytes, format).map(|(score, _)| score)
}

/// Lit un fichier et renvoie la partition avec son rapport de pertes.
///
/// [`Score::report`] contient déjà le rapport ; la seconde valeur en est une
/// copie, pour que les appelants qui ne veulent que le rapport n'aient pas à
/// garder la partition entière. [`read`] est l'ancienne signature : elle
/// ignore cette copie.
pub fn read_with_report(bytes: &[u8], format: Format) -> Result<(Score, model::ConversionReport)> {
    let score = match format {
        Format::Mscz | Format::Mscx => hooks::read_musescore(bytes, format)?,
        Format::MusicXml => hooks::read_musicxml(bytes)?,
        Format::Mxl => hooks::read_mxl(bytes)?,
        Format::Mei => hooks::read_mei(bytes)?,
        Format::Ly => hooks::read_lilypond(bytes)?,
        Format::Abc => hooks::read_abc(bytes, false)?,
        Format::Midi => hooks::read_midi(bytes)?,
        Format::Gabc => hooks::read_gabc(bytes)?,
        Format::Capx => hooks::read_capx(bytes)?,
        Format::Mus => hooks::read_mus(bytes)?,
        Format::Musx => hooks::read_musx(bytes)?,
        Format::Svg => {
            return Err(Error::FormatNonPrisEnCharge {
                format,
                sens: Sens::Lecture,
            })
        }
    };
    let report = score.report.clone();
    Ok((score, report))
}

/// Lit un ABC avec le dialecte grégorien additif.
///
/// Sans `gregorian`, l'appel est identique à [`read`]. Avec `gregorian`, un
/// document portant `I:chant=gregorian` est reconstruit en charge L6 ; les
/// autres documents ABC suivent le lecteur ordinaire. Sans la feature
/// `abc-import`, renvoie [`Error::FormatNonPrisEnCharge`].
#[cfg(feature = "abc-import")]
pub fn read_abc_with_dialect(bytes: &[u8], gregorian: bool) -> Result<Score> {
    hooks::read_abc(bytes, gregorian)
}

/// Lit un MIDI avec des options d'import explicites.
///
/// Les options par défaut sont celles de `MidiOperations::Opers` ; cette
/// variante sert à reproduire une configuration précise de MuseScore (tests
/// amont `dontSimplify`, `maxVoiceCount`). Sans la feature `midi-import`,
/// renvoie [`Error::FormatNonPrisEnCharge`].
#[cfg(feature = "midi-import")]
pub fn read_midi_with(bytes: &[u8], options: &MidiImportOptions) -> Result<Score> {
    scoretk_midi_import::read_midi_with(bytes, options)
        .map_err(|error| Error::MidiImport(error.to_string()))
}

/// Lit un LilyPond `.ly` en résolvant ses `\include` par un rappel.
///
/// `resolve(chemin_demandé, chemin_du_fichier_qui_inclut)` renvoie le texte du
/// fichier inclus ou `None` s'il est introuvable. Le rappel évite toute
/// entrée/sortie dans la façade : c'est l'appelant qui lit les fichiers, comme
/// la CLI (`docs/agents/lilypond.md` § 1). Les fichiers de langue de LilyPond
/// et les fichiers livrés sans musique ne passent pas par le rappel. Sans la
/// feature `lilypond-import`, la fonction renvoie
/// [`Error::FormatNonPrisEnCharge`].
pub fn read_lilypond_with_includes(
    bytes: &[u8],
    resolve: &mut dyn FnMut(&str, Option<&str>) -> Option<String>,
) -> Result<Score> {
    hooks::read_lilypond_with_includes(bytes, resolve)
}

/// Lit un `.ly` en activant explicitement le dialecte grégorien à la lecture.
///
/// Additif : [`read`] et [`read_lilypond_with_includes`] gardent le dialecte
/// ordinaire ; l'option de lecture suit celle de l'écriture
/// (`Options::ly_gregorian`, `--ly-gregorian` de la CLI).
pub fn read_lilypond_with_dialect(bytes: &[u8], gregorian: bool) -> Result<Score> {
    hooks::read_lilypond_with_dialect(bytes, gregorian)
}

/// Variante de [`read_lilypond_with_includes`] avec dialecte grégorien
/// explicitement choisi, pour les appelants qui résolvent les `\include`.
pub fn read_lilypond_with_includes_and_dialect(
    bytes: &[u8],
    resolve: &mut dyn FnMut(&str, Option<&str>) -> Option<String>,
    gregorian: bool,
) -> Result<Score> {
    hooks::read_lilypond_with_includes_and_dialect(bytes, resolve, gregorian)
}

/// Liste les `\score` d'un `.ly` avec la recommandation du lecteur.
///
/// Les index renvoyés sont stables et servent à
/// [`LyReadOptions::score`]. Chaque candidat porte son `\book`, ses métadonnées
/// et les marqueurs `\layout`/`\midi` seul/`\unfoldRepeats`/`\transpose`.
#[cfg(feature = "lilypond-import")]
pub fn lilypond_scores(bytes: &[u8]) -> Result<ScoreCandidates> {
    hooks::lilypond_scores(bytes)
}

/// Variante de [`lilypond_scores`] avec résolveur d'`\include`.
#[cfg(feature = "lilypond-import")]
pub fn lilypond_scores_with_includes(
    bytes: &[u8],
    resolve: &mut dyn FnMut(&str, Option<&str>) -> Option<String>,
) -> Result<ScoreCandidates> {
    hooks::lilypond_scores_with_includes(bytes, resolve)
}

/// Lit un `.ly` en choisissant un candidat par son index.
///
/// `options.score: None` suit la recommandation : le résultat est alors celui
/// de [`read`]. Un index hors limites renvoie une erreur explicite.
#[cfg(feature = "lilypond-import")]
pub fn read_lilypond_with_options(bytes: &[u8], options: &LyReadOptions) -> Result<Score> {
    hooks::read_lilypond_with_options(bytes, options)
}

/// Variante de [`read_lilypond_with_options`] avec résolveur d'`\include`.
#[cfg(feature = "lilypond-import")]
pub fn read_lilypond_with_includes_and_options(
    bytes: &[u8],
    resolve: &mut dyn FnMut(&str, Option<&str>) -> Option<String>,
    options: &LyReadOptions,
) -> Result<Score> {
    hooks::read_lilypond_with_includes_and_options(bytes, resolve, options)
}

/// Écrit le modèle pivot dans le format demandé.
///
/// MusicXML et `.mxl` passent par `scoretk-musicxml-export` ; `.mxl` réutilise
/// son archive ZIP (`META-INF/container.xml` + `score.xml`), identique à
/// `saveMxl` de MuseScore. Les autres formats passent par le crate de leur
/// sens, branché par la feature `<format>-export` ; sans elle, [`write`]
/// renvoie [`Error::FormatNonPrisEnCharge`].
pub fn write(score: &Score, format: Format, options: &Options) -> Result<Vec<u8>> {
    write_with_report(score, format, options).map(|(bytes, _)| bytes)
}

/// Écrit le modèle et renvoie les octets avec le rapport de pertes complet.
///
/// Le rapport reprend d'abord [`Score::report`] (pertes observées à la
/// lecture), puis les pertes proprement liées à l'écriture dans `format`.
/// [`write`] est l'ancienne signature : elle ignore le rapport.
pub fn write_with_report(
    score: &Score,
    format: Format,
    options: &Options,
) -> Result<(Vec<u8>, model::ConversionReport)> {
    let bytes = match format {
        Format::MusicXml => hooks::write_musicxml(score, options)?,
        Format::Mxl => hooks::write_mxl(score, options)?,
        Format::Mei => hooks::write_mei(score, options)?,
        Format::Midi => hooks::write_midi(score, options)?,
        Format::Mscx => hooks::write_mscx(score)?,
        Format::Mscz => hooks::write_mscz(score)?,
        Format::Ly => hooks::write_lilypond(score, options.ly_gregorian)?,
        Format::Abc => hooks::write_abc(score, options.abc_gregorian)?,
        Format::Gabc => hooks::write_gabc(score)?,
        Format::Capx => hooks::write_capx(score)?,
        Format::Mus | Format::Musx => {
            return Err(Error::FormatNonPrisEnCharge {
                format,
                sens: Sens::Ecriture,
            })
        }
        Format::Svg => hooks::write_svg(score, options.page.unwrap_or(0))?,
    };
    let mut report = score.report.clone();
    record_write_losses(score, format, &mut report);
    Ok((bytes, report))
}

/// Grave une page en SVG (feature `engrave`).
///
/// `options.page` choisit la page (0 par défaut) ; les autres options n'ont
/// aucun effet sur la gravure. La sortie est identique à celle de
/// [`write`] avec `Format::Svg`, qui grave la page 0.
#[cfg(feature = "engrave")]
pub fn write_svg(score: &Score, _options: &Options, page: usize) -> Result<Vec<u8>> {
    let _ = _options;
    hooks::write_svg(score, page)
}

/// Grave une page avec les options de rendu demandées (feature `engrave`).
/// Sans options, le résultat est identique à [`write_svg`].
#[cfg(feature = "engrave")]
pub fn write_svg_with_options(
    score: &Score,
    options: &EngraveOptions,
    page: usize,
) -> Result<Vec<u8>> {
    hooks::write_svg_with_options(score, options, page)
}

/// Comme [`write_svg_with_options`], avec des options de rendu SVG : texte en
/// contours, fond de page. [`SvgOptions::default`] donne la même sortie.
#[cfg(feature = "engrave")]
pub fn write_svg_with_render_options(
    score: &Score,
    options: &EngraveOptions,
    page: usize,
    render: &SvgOptions,
) -> Result<Vec<u8>> {
    hooks::write_svg_with_render_options(score, options, page, render)
}

/// Prend possession du score et renvoie un handle qui peut être relayouté
/// à une autre largeur sans relire la source (feature `engrave`).
#[cfg(feature = "engrave")]
pub fn engrave(score: Score, options: &EngraveOptions) -> Result<Engraver> {
    hooks::engrave(score, options)
}

/// Décrit une page gravée en JSON avec des options explicites.
#[cfg(feature = "engrave")]
pub fn write_layout_with_options(
    score: &Score,
    options: &EngraveOptions,
    page: usize,
) -> Result<Vec<u8>> {
    hooks::write_layout_with_options(score, options, page)
}

/// Rend une page d'un handle déjà gravé, après un `relayout` éventuel.
#[cfg(feature = "engrave")]
pub fn engrave_page_svg(engraver: &Engraver, page: usize) -> Vec<u8> {
    scoretk_render_svg::render_page(&engraver.page(page), engraver.spec()).into_bytes()
}

/// Comme [`engrave_page_svg`], avec des options de rendu SVG.
#[cfg(feature = "engrave")]
pub fn engrave_page_svg_with(engraver: &Engraver, page: usize, render: &SvgOptions) -> Vec<u8> {
    scoretk_render_svg::render_page_with(&engraver.page(page), engraver.spec(), render).into_bytes()
}

/// Un SVG par système d'une page gravée, dans l'ordre, recadré sur son encre
/// (sans le cadre de titre). Voir [`SystemSvg`].
#[cfg(feature = "engrave")]
pub fn engrave_page_system_svgs(
    engraver: &Engraver,
    page: usize,
    render: &SvgOptions,
) -> Vec<SystemSvg> {
    scoretk_render_svg::render_systems(&engraver.page(page), engraver.spec(), render)
}

/// Décrit une page d'un handle déjà gravé en JSON (sans reconstruire la
/// gravure), après un `relayout` éventuel.
#[cfg(feature = "engrave")]
pub fn engrave_page_layout(engraver: &Engraver, page: usize) -> Vec<u8> {
    engraver.page_layout(page).to_json().into_bytes()
}

/// Page d'un identifiant stable dans un handle déjà gravé (0-basé ou `None`).
#[cfg(feature = "engrave")]
pub fn engrave_page_of_element(engraver: &Engraver, id: &str) -> Option<usize> {
    engraver.page_of_element(id)
}

/// Refait la mise en page d'un handle qui possède son score, sans relecture.
#[cfg(feature = "engrave")]
pub fn relayout(engraver: &mut Engraver, options: &EngraveOptions) -> Result<()> {
    hooks::relayout(engraver, options)
}

/// Décrit la page gravée en JSON : taille de page, systèmes, mesures et
/// notes (identifiant stable, boîte, page). Les coordonnées sont des entiers
/// en 1/1024 d'espace de portée, sans dépendance de sérialisation.
#[cfg(feature = "engrave")]
pub fn write_layout(score: &Score, page: usize) -> Result<Vec<u8>> {
    hooks::write_layout(score, page)
}

/// Renvoie l'index de la page (0-based) contenant la note d'identifiant `id`,
/// ou `None`. Équivalent de `getPageWithElement` de Verovio.
#[cfg(feature = "engrave")]
pub fn page_of_element(score: &Score, id: &str) -> Result<Option<usize>> {
    hooks::page_of_element(score, id)
}

/// Ajoute au rapport les blocs que l'écrivain de `format` ne peut pas rendre.
///
/// L5 n'est pas transporté par tous les formats : les pertes sont comptées
/// ici, sans modifier les octets produits (voir `docs/agents/model-modularisation.md`).
fn record_write_losses(score: &Score, format: Format, report: &mut model::ConversionReport) {
    let writes_credits = matches!(
        format,
        Format::MusicXml | Format::Mxl | Format::Mscx | Format::Mscz
    );
    let writes_tbox = writes_credits || matches!(format, Format::Ly);
    if !writes_credits {
        for _ in &score.engraving.credits {
            report.record(model::Layers::ENGRAVING, "credit", None, None);
        }
    }
    if !writes_tbox {
        for _ in &score.engraving.tbox_texts {
            report.record(model::Layers::ENGRAVING, "tbox-text", None, None);
        }
    }
}

/// Écrit une partition en MusicXML et en MIDI, avec la carte des temps du
/// rendu MIDI.
///
/// Le MusicXML est le même que [`write`] avec [`Options::default`], à une
/// exception près : `ExportOptions::stable_ids` est forcé, donc chaque
/// `<measure>` et chaque `<note>` porte un attribut `id` **et** `xml:id`
/// (même valeur). Ces identifiants correspondent exactement à
/// `MeasureSync::xml_id` et `NoteSync::xml_id` de la carte des temps, ce qui
/// permet d'associer un évènement de la carte à un élément du MusicXML.
///
/// Les reprises suivent `options.midi.expand_repeats`. La carte et le MIDI
/// sont produits par le même rendu : les ticks de la carte sont ceux du
/// fichier, pauses de section comprises. Voir `docs/agents/timemap.md`.
///
/// La fonction exige les features `midi-export` (carte des temps et MIDI) et
/// `musicxml-export` (MusicXML identifié) : elle est absente si l'une des deux
/// manque.
#[cfg(all(feature = "midi-export", feature = "musicxml-export"))]
pub fn write_playback(score: &Score, options: &Options) -> Result<PlaybackOutput> {
    let export = scoretk_musicxml_export::ExportOptions {
        stable_ids: true,
        ..options.export_options()
    };
    let musicxml = scoretk_musicxml_export::export_musicxml_with(score, &export)?.into_bytes();
    let (midi, timemap) = hooks::write_playback(score, options)?;
    Ok(PlaybackOutput {
        musicxml,
        midi,
        timemap,
    })
}
