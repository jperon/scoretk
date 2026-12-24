// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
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

//! CLI `scoretk` : convertit une partition d'un format à un autre.
//!
//! Les formats sont déduits des extensions : entrée `.mscz`/`.mscx`/… et
//! sortie `.musicxml`/`.mxl`/…. `--from` et `--to` forcent le choix, ce qui
//! est nécessaire quand l'entrée ou la sortie est `-` (stdin/stdout).
//!
//! La date d'encodage MusicXML est celle du jour en UTC, comme dans l'export
//! de `scoretk-core` ; `--encoding-date` la fige pour des sorties reproductibles.
//! Seule cette CLI touche au système de fichiers.
//!
//! Codes de sortie : 0 succès, 1 échec de conversion, 2 usage invalide,
//! 3 entrée délibérément non prise en charge (version ou format), voir
//! [`EXIT_UNSUPPORTED`].

use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use clap::{CommandFactory, Parser};

// Measuring allocator behind `memory-report` only: the delivered CLI never
// links dhat (see docs/agents/engraving.md, "Resource budget (Kobo Mini)").
#[cfg(feature = "memory-report")]
#[global_allocator]
static ALLOCATOR: dhat::Alloc = dhat::Alloc;

use scoretk::{Format, MidiOptions, Options, Score};

/// Version affichée par `--version` : en plus du numéro, la licence et
/// l'absence de garantie (GPL §0, « Appropriate Legal Notices »).
const VERSION_LINE: &str = concat!(
    env!("CARGO_PKG_VERSION"),
    "\nLicence : GNU GPL version 3 seulement (GPL-3.0-only), sans aucune garantie ;",
    "\nvoir le fichier LICENSE ou <https://www.gnu.org/licenses/gpl-3.0.html>."
);

/// Code de sortie d'une entrée délibérément non prise en charge.
///
/// Distinct d'un échec de conversion (1) et d'un usage invalide (2) : les
/// scripts de mesure excluent ces fichiers de leur numérateur et de leur
/// dénominateur au lieu de les compter comme des régressions. Voir
/// `scoretk::Error::is_unsupported`.
const EXIT_UNSUPPORTED: u8 = 3;

/// Boîte à outils de conversion de partitions (MuseScore, MusicXML, LilyPond,
/// ABC, MIDI).
#[derive(Debug, Parser)]
#[command(
    name = "scoretk",
    version = VERSION_LINE,
    about,
    after_help = "Codes de sortie : 0 succès ; 1 échec de conversion ; \
                  2 usage invalide ; 3 entrée non prise en charge \
                  (version ou format délibérément non supporté, par exemple \
                  MuseScore < 1.15)."
)]
struct Cli {
    /// Fichier d'entrée, ou « - » pour l'entrée standard
    #[arg(required_unless_present = "list_formats")]
    input: Option<String>,

    /// Fichier de sortie, ou « - » pour la sortie standard
    #[arg(short, long, value_name = "SORTIE")]
    output: Option<String>,

    /// Force le format d'entrée (mscz, mscx, musicxml, mxl, mei, ly, abc, midi, gabc, capx)
    #[arg(long, value_name = "FORMAT", value_parser = parse_format)]
    from: Option<Format>,

    /// Force le format de sortie (mscz, mscx, musicxml, mxl, mei, ly, abc, midi, gabc, capx)
    #[arg(long, value_name = "FORMAT", value_parser = parse_format)]
    to: Option<Format>,

    /// Affiche les formats reconnus et les sens pris en charge
    #[arg(long)]
    list_formats: bool,

    /// Date d'encodage MusicXML au format AAAA-MM-JJ (par défaut : aujourd'hui
    /// en UTC)
    #[arg(long, value_name = "AAAA-MM-JJ", value_parser = parse_encoding_date)]
    encoding_date: Option<String>,

    /// Export MusicXML : porteurs XSD 4.0 standard au-delà de 4.7.4
    /// (tailles de crédits omises, lignes invisibles, n-olets 1:1…). Le défaut
    /// reste octet pour octet conforme à MuseScore 4.7.4.
    #[arg(long)]
    xml_full_support: bool,

    /// LilyPond : notation grégorienne d'ancien style en lecture et en
    /// écriture (VaticanaVoice/VaticanaStaff, `\[ … \]`, articulations et
    /// divisiones, Notation Reference §17.4). Additif : le `.ly` par défaut ne
    /// change pas.
    #[arg(long)]
    ly_gregorian: bool,

    /// LilyPond : affiche les `\score` candidats avec la recommandation, sans
    /// convertir (une ligne par candidat, `*` sur la recommandation)
    #[arg(long)]
    ly_list_scores: bool,

    /// LilyPond : lit le `\score` d'index `N` (voir `--ly-list-scores`), au
    /// lieu de la recommandation
    #[arg(long, value_name = "N")]
    ly_score: Option<usize>,

    /// ABC : porteurs 2.1 du chant grégorien (`!symbole!` définis par `U:`,
    /// annotations `"^…"`, champs `N:`/`I:`, §3.1/§4.14/§4.16/§4.19).
    /// Additif en lecture et en écriture : le `.abc` par défaut ne change pas.
    #[arg(long)]
    abc_gregorian: bool,

    /// Ne pas dérouler les reprises dans la sortie MIDI
    #[arg(long)]
    no_expand_repeats: bool,

    /// Import MIDI : ne pas simplifier les durées (`simplifyDurations`)
    #[arg(long)]
    midi_no_simplify: bool,

    /// Import MIDI : plus petite valeur de quantification, en fraction de
    /// ronde (`quantValue` : 4, 8, 16 par défaut, 32…)
    #[arg(long, value_name = "N", value_parser = parse_quant_value)]
    midi_quant: Option<u16>,

    /// Export MIDI : écrit les textes et repères que le SMF porte (`FF 01`,
    /// `FF 02`, `FF 06`), absents de l'export MuseScore 4.7.4. Mode secondaire
    /// à préfixes privés `@ST:`/`@SY:`/`@TK:`.
    #[arg(long)]
    midi_text: bool,

    /// MIDI : porteurs SMF standard uniquement (textes, repères, cue points,
    /// RP-026, ticks exacts), sans préfixe privé. Le défaut reste 4.7.4.
    #[arg(long)]
    midi_full_support: bool,

    /// Import MIDI : fidélité SMF additive — quantification au tick source
    /// (1/1920 de ronde), sans n-olets ni simplification de durée. Le défaut
    /// reste l'import MuseScore 4.7.4 (double croche).
    #[arg(long, conflicts_with = "midi_quant")]
    midi_exact_ticks: bool,

    /// Import MIDI : ne pas changer de clef (`changeClef`)
    #[arg(long)]
    midi_no_change_clef: bool,

    /// Import MIDI : nombre maximal de voix, 1 à 4 (`maxVoiceCount`)
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u8).range(1..=4))]
    midi_voices: Option<u8>,

    /// Import MIDI : détecter et noter les n-olets (`<time-modification>`)
    #[arg(long)]
    midi_tuplet_notation: bool,

    /// Import MIDI : verrouiller `doStaffSplit` sur false (tests amont)
    #[arg(long, conflicts_with = "midi_staff_split")]
    midi_no_staff_split: bool,

    /// Import MIDI : verrouiller `doStaffSplit` sur true (tests amont)
    #[arg(long)]
    midi_staff_split: bool,

    /// Sortie SVG : page à graver, à partir de 0 (par défaut : la première)
    #[arg(long, value_name = "N")]
    page: Option<usize>,

    /// Sortie SVG : écrire les textes en contours `<path>` au lieu de `<text>`
    /// (lecteurs SVG qui ignorent `<text>`, comme celui de SILE)
    #[arg(long)]
    svg_outlines: bool,

    /// Sortie SVG : ne pas peindre le fond blanc
    #[arg(long)]
    svg_no_background: bool,

    /// Sortie SVG : un fichier par système (`sortie-1.svg`, `sortie-2.svg`…),
    /// numérotés sur toutes les pages, recadrés sur leur encre et sans titres
    #[arg(long, conflicts_with = "page")]
    svg_systems: bool,

    /// Sortie SVG : dessiner les en-têtes, pieds de page, copyright et numéros
    /// de page du style (mode page ; absent, le SVG reste identique)
    #[arg(long)]
    svg_header_footer: bool,

    /// Gravure : écrit la description JSON de la page au lieu du SVG
    #[arg(long)]
    layout_json: bool,

    /// Gravure : zoom, 1.0 = taille d'écran par défaut (Verovio scale / 40)
    #[arg(long, value_name = "F", default_value_t = 1.0)]
    engrave_scale: f64,

    /// Gravure : largeur de page affichée en pixels
    #[arg(long, value_name = "PX")]
    page_width_px: Option<u32>,

    /// Gravure : hauteur de page affichée en pixels
    #[arg(long, value_name = "PX")]
    page_height_px: Option<u32>,

    /// Gravure : interpréter les pixels comme une page Verovio (7,2 px/sp à 40 %)
    #[arg(long)]
    verovio_units: bool,

    /// Gravure : ignorer les ruptures encodées (Verovio `breaks: auto`)
    #[arg(long)]
    auto_breaks: bool,

    /// Gravure : réduire la hauteur de page au contenu (adjustPageHeight)
    #[arg(long)]
    adjust_page_height: bool,

    /// Gravure : un système par page (mode horizontal de cantus)
    #[arg(long)]
    one_system_per_page: bool,

    /// Gravure : taille des paroles en unités MEI (4.5 par défaut)
    #[arg(long, value_name = "U", default_value_t = 4.5)]
    lyric_size: f64,

    /// Gravure : `lyricSize` Verovio explicite (1 unité = 1/2 portée)
    #[arg(long, value_name = "U")]
    verovio_lyric_size: Option<f64>,

    /// Gravure : masquer les portées vides sauf sur le premier système
    #[arg(long)]
    hide_empty_staves: bool,

    /// Gravure : ne pas couper les ligatures entre syllabes différentes
    /// (par défaut les portées chantées coupent aux changements de syllabe)
    #[arg(long)]
    no_syllabic_beams: bool,

    /// Gravure : transposition en demi-tons signés
    #[arg(long, value_name = "N", default_value_t = 0)]
    transpose_semitones: i32,

    /// Gravure : taille d'une partie, `INDEX=POURCENT` (répétable)
    #[arg(long, value_name = "INDEX=POURCENT")]
    part_mag: Vec<String>,

    /// Gravure : exclure une partie, par index 0-basé (répétable)
    #[arg(long, value_name = "INDEX")]
    exclude_part: Vec<usize>,

    /// Gravure : plage de mesures `DEBUT:FIN` (0-basé, `FIN` exclusif)
    #[arg(long, value_name = "DEBUT:FIN")]
    measure_range: Option<String>,

    /// Gravure : refaire la mise en page à cette largeur sans relire le score
    #[arg(long, value_name = "PX")]
    relayout_width_px: Option<u32>,
}

/// Valeur de quantification MIDI acceptée : une puissance de deux ≥ 4.
fn parse_quant_value(valeur: &str) -> Result<u16, String> {
    let quant: u16 = valeur
        .parse()
        .map_err(|_| format!("valeur de quantification invalide : {valeur}"))?;
    if quant >= 4 && quant.is_power_of_two() {
        Ok(quant)
    } else {
        Err(format!(
            "valeur de quantification invalide : {valeur} (4, 8, 16, 32, 64, 128, 256, 512 ou 1024)"
        ))
    }
}

/// Analyser une surcharge `INDEX=POURCENT` de taille de partie.
fn parse_part_mag(value: &str) -> Result<(usize, i32), String> {
    let (part, percent) = value
        .split_once('=')
        .ok_or_else(|| format!("part_mag invalide : {value} (attendu INDEX=POURCENT)"))?;
    let part = part
        .parse::<usize>()
        .map_err(|_| format!("index de partie invalide : {part}"))?;
    let percent = percent
        .parse::<i32>()
        .map_err(|_| format!("pourcentage invalide : {percent}"))?;
    Ok((part, percent))
}

/// Analyse une plage `DEBUT:FIN` de mesures (0-basé, `FIN` exclusif).
fn parse_measure_range(value: &str) -> Result<scoretk::MeasureRange, String> {
    let (start, end) = value
        .split_once(':')
        .ok_or_else(|| format!("measure-range invalide : {value} (attendu DEBUT:FIN)"))?;
    let (start, end) = (start.parse::<usize>(), end.parse::<usize>());
    let (Ok(start), Ok(end)) = (start, end) else {
        return Err(format!(
            "measure-range invalide : {value} (indices attendus)"
        ));
    };
    if start >= end {
        return Err(format!(
            "measure-range invalide : {value} (DEBUT doit être < FIN)"
        ));
    }
    Ok(scoretk::MeasureRange { start, end })
}

fn main() -> ExitCode {
    // dhat starts before input is read and reports after the SVG is written;
    // the diagnostic is mandatory only for the engraving measurement path.
    #[cfg(feature = "memory-report")]
    let _profiler = dhat::Profiler::new_heap();

    let cli = Cli::parse();

    if cli.list_formats {
        print_formats();
        return ExitCode::SUCCESS;
    }

    // `clap` garantit la présence de `input` hors `--list-formats`.
    let input = cli.input.expect("entrée exigée par clap");
    let bytes = match read_input(&input) {
        Ok(bytes) => bytes,
        Err(message) => return fail(&message),
    };

    let from = match input_format(cli.from, &input, &bytes) {
        Ok(format) => format,
        Err(message) => return fail(&message),
    };
    if cli.ly_list_scores {
        return list_ly_scores(&bytes, from, &input);
    }

    let to = if cli.layout_json {
        // `--layout-json` chooses its own output; `-o` may end in `.json`.
        None
    } else {
        match output_format(cli.to, cli.output.as_deref()) {
            Ok(format) => Some(format),
            Err(message) => return fail(&message),
        }
    };

    if (cli.svg_outlines || cli.svg_no_background || cli.svg_systems || cli.svg_header_footer)
        && to != Some(Format::Svg)
    {
        usage_error(
            "--svg-outlines, --svg-no-background, --svg-systems et --svg-header-footer exigent une sortie SVG",
        );
    }
    let render = scoretk::SvgOptions {
        text_outlines: cli.svg_outlines,
        background: !cli.svg_no_background,
    };

    // Options d'import MIDI explicites (`MidiOperations`) : la CLI les
    // transmet telles quelles, ce qui permet de reproduire une configuration
    // de référence MuseScore.
    let mut midi_options = scoretk::MidiImportOptions::default();
    let mut custom_midi = false;
    if cli.midi_no_simplify {
        midi_options.simplify_durations = false;
        custom_midi = true;
    }
    if cli.midi_exact_ticks {
        midi_options = scoretk::MidiImportOptions {
            smf_exact_ticks: true,
            ..midi_options
        };
        custom_midi = true;
    }
    if cli.midi_full_support {
        midi_options = scoretk::MidiImportOptions {
            full_support: true,
            ..midi_options
        };
        custom_midi = true;
    }
    if let Some(quant) = cli.midi_quant {
        midi_options.quant_value = match quant {
            4 => scoretk::QuantValue::Q4,
            8 => scoretk::QuantValue::Q8,
            16 => scoretk::QuantValue::Q16,
            32 => scoretk::QuantValue::Q32,
            64 => scoretk::QuantValue::Q64,
            128 => scoretk::QuantValue::Q128,
            256 => scoretk::QuantValue::Q256,
            512 => scoretk::QuantValue::Q512,
            _ => scoretk::QuantValue::Q1024,
        };
        custom_midi = true;
    }
    if cli.midi_no_change_clef {
        midi_options.change_clef = false;
        custom_midi = true;
    }
    if cli.midi_tuplet_notation {
        midi_options.tuplet_notation = true;
        custom_midi = true;
    }
    if cli.midi_no_staff_split {
        midi_options.do_staff_split = false;
        midi_options.allow_staff_split_redefinition = false;
        custom_midi = true;
    }
    if cli.midi_staff_split {
        midi_options.do_staff_split = true;
        midi_options.allow_staff_split_redefinition = false;
        custom_midi = true;
    }
    if let Some(voices) = cli.midi_voices {
        midi_options.max_voice_count = match voices {
            1 => scoretk::VoiceCount::V1,
            2 => scoretk::VoiceCount::V2,
            3 => scoretk::VoiceCount::V3,
            _ => scoretk::VoiceCount::V4,
        };
        custom_midi = true;
    }

    let score = if from == scoretk::Format::Midi && custom_midi {
        match scoretk::read_midi_with(&bytes, &midi_options) {
            Ok(score) => score,
            Err(error) if error.is_unsupported() => {
                return fail_unsupported(&format!("{input} : {error}"));
            }
            Err(error) => return fail(&format!("{input} : {error}")),
        }
    } else {
        match read_score(
            &bytes,
            from,
            &input,
            cli.ly_gregorian,
            cli.abc_gregorian,
            cli.ly_score,
        ) {
            Ok(score) => score,
            Err(error) if error.is_unsupported() => {
                return fail_unsupported(&format!("{input} : {error}"));
            }
            Err(error) => return fail(&format!("{input} : {error}")),
        }
    };

    let options = Options {
        encoding_date: cli.encoding_date.unwrap_or_else(today_utc),
        midi: MidiOptions {
            expand_repeats: !cli.no_expand_repeats,
            smf_text: cli.midi_text,
        },
        midi_full_support: cli.midi_full_support,
        xml_full_support: cli.xml_full_support,
        ly_gregorian: cli.ly_gregorian,
        abc_gregorian: cli.abc_gregorian,
        page: cli.page,
        ..Options::default()
    };

    let mut engrave_options = scoretk::EngraveOptions {
        scale: cli.engrave_scale,
        page_width_px: cli.page_width_px,
        page_height_px: cli.page_height_px,
        page_units: if cli.verovio_units {
            scoretk::PageUnits::Verovio
        } else {
            scoretk::PageUnits::Score
        },
        ignore_encoded_breaks: cli.auto_breaks,
        adjust_page_height: cli.adjust_page_height,
        one_system_per_page: cli.one_system_per_page,
        lyric_size: cli.lyric_size,
        hide_empty_staves: cli.hide_empty_staves,
        syllabic_beams: !cli.no_syllabic_beams,
        transpose_semitones: cli.transpose_semitones,
        header_footer: cli.svg_header_footer,
        ..scoretk::EngraveOptions::default()
    };
    if let Some(size) = cli.verovio_lyric_size {
        engrave_options.lyric_size = size;
        engrave_options.lyric_size_mei = Some(size);
    }
    for value in &cli.part_mag {
        match parse_part_mag(value) {
            Ok(entry) => engrave_options.part_mag_percent.push(entry),
            Err(message) => return fail(&message),
        }
    }
    engrave_options.exclude_parts = cli.exclude_part.clone();
    if let Some(value) = cli.measure_range.as_deref() {
        match parse_measure_range(value) {
            Ok(range) => engrave_options.measure_range = Some(range),
            Err(message) => return fail(&message),
        }
    }

    if let Some(width) = cli.relayout_width_px {
        let omitted = omitted_summary(&score, &engrave_options);
        // The score is moved into the engraver: no second read, no copy.
        let mut handle = match scoretk::engrave(score, &engrave_options) {
            Ok(handle) => handle,
            Err(error) => return fail(&format!("{input} → gravure : {error}")),
        };
        engrave_options.page_width_px = Some(width);
        if let Err(error) = handle.relayout(&engrave_options) {
            return fail(&format!("{input} → nouvelle mise en page : {error}"));
        }
        warn_omitted(omitted);
        if cli.svg_systems {
            return write_systems(&handle, &render, cli.output.as_deref());
        }
        let output = scoretk::engrave_page_svg_with(&handle, cli.page.unwrap_or(0), &render);
        return match cli.output.as_deref() {
            None | Some("-") => write_stdout(&output),
            Some(path) => write_file(path, &output),
        };
    }

    if cli.layout_json {
        let page = cli.page.unwrap_or(0);
        let output = match scoretk::write_layout_with_options(&score, &engrave_options, page) {
            Ok(output) => output,
            Err(error) => return fail(&format!("{input} → layout JSON : {error}")),
        };
        warn_omitted(omitted_summary(&score, &engrave_options));
        return match cli.output.as_deref() {
            None | Some("-") => write_stdout(&output),
            Some(path) => write_file(path, &output),
        };
    }

    let to = to.expect("format de sortie exigé hors --layout-json");
    if cli.svg_systems {
        let omitted = omitted_summary(&score, &engrave_options);
        let handle = match scoretk::engrave(score, &engrave_options) {
            Ok(handle) => handle,
            Err(error) => return fail(&format!("{input} → gravure : {error}")),
        };
        warn_omitted(omitted);
        return write_systems(&handle, &render, cli.output.as_deref());
    }
    let output = if to == scoretk::Format::Svg {
        match scoretk::write_svg_with_render_options(
            &score,
            &engrave_options,
            cli.page.unwrap_or(0),
            &render,
        ) {
            Ok(output) => {
                warn_omitted(omitted_summary(&score, &engrave_options));
                output
            }
            Err(error) => return fail(&format!("{input} → {to} : {error}")),
        }
    } else {
        match scoretk::write(&score, to, &options) {
            Ok(output) => output,
            Err(error) => return fail(&format!("{input} → {to} : {error}")),
        }
    };

    match cli.output.as_deref() {
        None | Some("-") => write_stdout(&output),
        Some(path) => write_file(path, &output),
    }
}

/// Erreur d'usage (code 2), au format de `clap`.
fn usage_error(message: &str) -> ! {
    Cli::command()
        .error(clap::error::ErrorKind::ArgumentConflict, message)
        .exit()
}

/// `--svg-systems` : un fichier par système, numérotés à partir de 1 sur
/// toutes les pages ; la sortie standard n'en accepte qu'un.
fn write_systems(
    engraver: &scoretk::Engraver,
    render: &scoretk::SvgOptions,
    output: Option<&str>,
) -> ExitCode {
    let drawings: Vec<_> = (0..engraver.page_count())
        .flat_map(|page| scoretk::engrave_page_system_svgs(engraver, page, render))
        .collect();
    let Some(path) = output.filter(|path| *path != "-") else {
        return match drawings.as_slice() {
            [] => ExitCode::SUCCESS,
            [only] => write_stdout(only.svg.as_bytes()),
            _ => usage_error(
                "--svg-systems : plusieurs systèmes, précisez un fichier de sortie avec -o",
            ),
        };
    };
    for (index, drawing) in drawings.iter().enumerate() {
        let file = numbered_path(Path::new(path), index + 1);
        if let Err(error) = std::fs::write(&file, &drawing.svg) {
            return fail(&format!(
                "écriture de {} impossible : {error}",
                file.display()
            ));
        }
    }
    ExitCode::SUCCESS
}

/// `dossier/x.svg` → `dossier/x-N.svg`.
fn numbered_path(path: &Path, number: usize) -> PathBuf {
    let mut name = path.file_stem().unwrap_or_default().to_os_string();
    name.push(format!("-{number}"));
    if let Some(extension) = path.extension() {
        name.push(".");
        name.push(extension);
    }
    path.with_file_name(name)
}

/// Lit l'entrée : fichier, ou entrée standard pour `-`.
fn read_input(input: &str) -> Result<Vec<u8>, String> {
    if input == "-" {
        let mut bytes = Vec::new();
        std::io::stdin()
            .lock()
            .read_to_end(&mut bytes)
            .map_err(|error| format!("lecture de l'entrée standard impossible : {error}"))?;
        return Ok(bytes);
    }
    std::fs::read(input).map_err(|error| format!("lecture de {input} impossible : {error}"))
}

/// Affiche les `\score` candidats d'un `.ly` et la recommandation.
fn list_ly_scores(bytes: &[u8], from: Format, input: &str) -> ExitCode {
    if from != Format::Ly {
        return fail("--ly-list-scores ne s'applique qu'à un fichier LilyPond");
    }
    let list = if input != "-" {
        let mut resolve = lilypond_resolver(Path::new(input));
        scoretk::lilypond_scores_with_includes(bytes, &mut resolve)
    } else {
        scoretk::lilypond_scores(bytes)
    };
    let list = match list {
        Ok(list) => list,
        Err(error) => return fail(&format!("{input} : {error}")),
    };
    for line in list.to_lines() {
        println!("{line}");
    }
    match list.recommended {
        Some(index) => println!("recommandation : {index}"),
        None => println!("aucune partition lisible"),
    }
    ExitCode::SUCCESS
}

/// Lit la partition : un fichier `.ly` passe par le résolveur d'inclusions du
/// disque, les autres formats par la façade.
fn read_score(
    bytes: &[u8],
    from: Format,
    input: &str,
    ly_gregorian: bool,
    abc_gregorian: bool,
    ly_score: Option<usize>,
) -> scoretk::Result<Score> {
    if from == Format::Ly {
        let options = scoretk::LyReadOptions {
            score: ly_score,
            gregorian: ly_gregorian,
        };
        if input != "-" {
            let mut resolve = lilypond_resolver(Path::new(input));
            return scoretk::read_lilypond_with_includes_and_options(bytes, &mut resolve, &options);
        }
        return scoretk::read_lilypond_with_options(bytes, &options);
    }
    if from == Format::Abc && abc_gregorian {
        return scoretk::read_abc_with_dialect(bytes, true);
    }
    scoretk::read(bytes, from)
}

/// Résolveur de `\include` pour un fichier `.ly` du disque.
///
/// Le chemin demandé est cherché d'abord dans le dossier du fichier qui
/// inclut, puis dans celui du fichier principal ; les `.` et `..` sont
/// normalisés. Aucune autre restriction n'est imposée.
fn lilypond_resolver(main: &Path) -> impl FnMut(&str, Option<&str>) -> Option<String> {
    let main_dir = main.parent().unwrap_or_else(|| Path::new("")).to_path_buf();
    move |requested, includer| {
        let includer_dir = includer
            .and_then(|path| Path::new(path).parent())
            .unwrap_or_else(|| Path::new(""));
        let candidates = [
            main_dir.join(includer_dir).join(requested),
            main_dir.join(requested),
        ];
        candidates
            .iter()
            .find_map(|path| std::fs::read_to_string(normalize_path(path)).ok())
    }
}

/// Normalise un chemin en résolvant `.` et `..` lexicalement.
fn normalize_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

/// Détermine le format d'entrée : `--from`, sinon l'extension, sinon le
/// contenu.
fn input_format(forced: Option<Format>, input: &str, bytes: &[u8]) -> Result<Format, String> {
    if let Some(format) = forced {
        return Ok(format);
    }
    if input != "-" {
        if let Some(format) = Format::from_path(input) {
            return Ok(format);
        }
    }
    Format::detect(bytes).ok_or_else(|| {
        if input == "-" {
            "format d'entrée indéterminé : précisez --from".to_owned()
        } else {
            format!("format d'entrée indéterminé pour {input} : précisez --from")
        }
    })
}

/// Détermine le format de sortie : `--to`, sinon l'extension du fichier de
/// sortie.
fn output_format(forced: Option<Format>, output: Option<&str>) -> Result<Format, String> {
    if let Some(format) = forced {
        return Ok(format);
    }
    match output {
        None | Some("-") => {
            Err("format de sortie indéterminé : précisez --to (sortie standard)".to_owned())
        }
        Some(path) => Format::from_path(path)
            .ok_or_else(|| format!("extension de sortie non reconnue pour {path} : précisez --to")),
    }
}

fn write_stdout(output: &[u8]) -> ExitCode {
    let stdout = std::io::stdout();
    let mut lock = stdout.lock();
    if let Err(error) = lock.write_all(output).and_then(|()| lock.flush()) {
        return fail(&format!(
            "écriture sur la sortie standard impossible : {error}"
        ));
    }
    ExitCode::SUCCESS
}

/// One line listing what the engraving leaves out, most frequent first, or
/// `None` when everything visible is drawn.
fn omitted_summary(score: &scoretk::Score, options: &scoretk::EngraveOptions) -> Option<String> {
    let mut counts = std::collections::BTreeMap::new();
    for loss in scoretk::omitted_elements(score, options).losses {
        *counts.entry(loss.item).or_insert(0usize) += 1;
    }
    let mut counts: Vec<_> = counts.into_iter().collect();
    // Stable sort: equal counts stay in name order.
    counts.sort_by_key(|&(_, count)| std::cmp::Reverse(count));
    let list: Vec<String> = counts
        .iter()
        .map(|(item, count)| format!("{count} {item}"))
        .collect();
    (!list.is_empty()).then(|| format!("éléments non gravés : {}", list.join(", ")))
}

fn warn_omitted(summary: Option<String>) {
    if let Some(summary) = summary {
        eprintln!("scoretk : {summary}");
    }
}

fn write_file(path: &str, output: &[u8]) -> ExitCode {
    if let Err(error) = std::fs::write(path, output) {
        return fail(&format!("écriture de {path} impossible : {error}"));
    }
    ExitCode::SUCCESS
}

fn fail(message: &str) -> ExitCode {
    eprintln!("scoretk : {message}");
    ExitCode::FAILURE
}

/// Échec dû à une entrée délibérément non prise en charge (code 3).
fn fail_unsupported(message: &str) -> ExitCode {
    eprintln!("scoretk : entrée non prise en charge : {message}");
    ExitCode::from(EXIT_UNSUPPORTED)
}

/// Tableau de `--list-formats`.
fn print_formats() {
    println!(
        "{:<9} {:<20} {:<8} ÉCRITURE",
        "FORMAT", "EXTENSIONS", "LECTURE"
    );
    for info in scoretk::formats() {
        let extensions = info
            .extensions()
            .iter()
            .map(|extension| format!(".{extension}"))
            .collect::<Vec<_>>()
            .join(", ");
        let yes_no = |supported: bool| if supported { "oui" } else { "non" };
        println!(
            "{:<9} {:<20} {:<8} {}",
            info.name(),
            extensions,
            yes_no(info.read),
            yes_no(info.write),
        );
    }
}

/// Analyse un nom de format pour `clap`.
fn parse_format(text: &str) -> Result<Format, String> {
    text.parse::<Format>().map_err(|error| error.to_string())
}

/// Valide `--encoding-date` : `AAAA-MM-JJ`, mois et jour plausibles.
fn parse_encoding_date(text: &str) -> Result<String, String> {
    let invalid = || {
        format!(
            "date d'encodage invalide : « {text} » (attendu AAAA-MM-JJ, par exemple 2026-11-16)"
        )
    };

    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return Err(invalid());
    }
    let digits = |range: std::ops::Range<usize>| -> Option<u32> {
        if bytes[range.clone()].iter().all(u8::is_ascii_digit) {
            text[range].parse().ok()
        } else {
            None
        }
    };
    let (_year, month, day) = match (digits(0..4), digits(5..7), digits(8..10)) {
        (Some(year), Some(month), Some(day)) => (year, month, day),
        _ => return Err(invalid()),
    };

    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return Err(invalid());
    }

    Ok(text.to_owned())
}

/// Date du jour en UTC, au format `AAAA-MM-JJ`.
fn today_utc() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0);
    let (year, month, day) = civil_from_days((seconds / 86_400) as i64);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Convertit un nombre de jours depuis l'époque Unix en date civile UTC.
///
/// Algorithme de Howard Hinnant (`civil_from_days`) : proleptique grégorien,
/// valable pour toutes les dates positives de l'ère commune, sans table ni
/// dépendance.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097; // [0, 146096]
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_prime + 2) / 5 + 1) as u32;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}
