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

//! Tests de la CLI `scoretk` lancée comme un vrai processus.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

fn binary() -> Command {
    Command::new(env!("CARGO_BIN_EXE_scoretk"))
}

fn corpus(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/corpus/v4")
        .join(name)
}

fn temp_dir() -> PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("scoretk-cli-{}-{unique}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("répertoire temporaire");
    dir
}

/// Ligne de `--list-formats` d'un format donné.
fn ligne_format(tableau: &str, format: &str) -> String {
    tableau
        .lines()
        .find(|ligne| {
            ligne
                .split_whitespace()
                .next()
                .is_some_and(|nom| nom == format)
        })
        .unwrap_or_else(|| panic!("tableau sans {format} : {tableau}"))
        .to_owned()
}

/// Sens (lecture, écriture) annoncés par la ligne d'un format.
fn sens_format(tableau: &str, format: &str) -> (String, String) {
    let ligne = ligne_format(tableau, format);
    let mut jetons = ligne.split_whitespace().rev();
    let ecriture = jetons.next().unwrap_or_default().to_owned();
    let lecture = jetons.next().unwrap_or_default().to_owned();
    (lecture, ecriture)
}

#[test]
fn list_formats() {
    let output = binary().arg("--list-formats").output().expect("exécution");
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).expect("UTF-8");
    for format in [
        "mscz", "mscx", "musicxml", "mxl", "mei", "ly", "abc", "midi", "gabc",
    ] {
        assert!(text.contains(format), "tableau sans {format} : {text}");
    }
    assert!(text.contains("LECTURE"));
    assert!(text.contains("ÉCRITURE"));

    // État réel des features activées par la CLI : les neuf formats se lisent
    // et s'écrivent (`.mxl` en lecture depuis t43, `.mei` depuis t44, `.gabc`
    // depuis le lot grégorien).
    let oui = ("oui".to_owned(), "oui".to_owned());
    assert_eq!(sens_format(&text, "mscz"), oui, "{text}");
    assert_eq!(sens_format(&text, "musicxml"), oui, "{text}");
    assert_eq!(sens_format(&text, "midi"), oui, "{text}");
    assert_eq!(sens_format(&text, "mxl"), oui, "{text}");
    assert_eq!(sens_format(&text, "mei"), oui, "{text}");
    assert_eq!(sens_format(&text, "ly"), oui, "{text}");
    assert_eq!(sens_format(&text, "abc"), oui, "{text}");
    assert_eq!(sens_format(&text, "gabc"), oui, "{text}");
}

#[test]
fn version_porte_la_licence() {
    let output = binary().arg("--version").output().expect("exécution");
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).expect("UTF-8");
    assert!(text.contains("GPL-3.0-only"), "{text}");
    assert!(text.contains("sans aucune garantie"), "{text}");
}

#[test]
fn mscx_vers_musicxml_sur_la_sortie_standard() {
    let output = binary()
        .arg(corpus("dynamics.mscx"))
        .args(["--to", "musicxml", "--encoding-date", "2026-11-17"])
        .output()
        .expect("exécution");
    assert!(output.status.success(), "{:?}", output.stderr);
    let text = String::from_utf8(output.stdout).expect("UTF-8");
    assert!(text.contains("<score-partwise"));
    assert!(text.contains("<encoding-date>2026-11-17</encoding-date>"));
}

#[test]
fn mscz_vers_musicxml_identique_a_scoretk_core() {
    let mscx = std::fs::read(corpus("dynamics.mscx")).expect("corpus");
    let mscz = mscz_from_mscx(&mscx);

    let dir = temp_dir();
    let input = dir.join("partition.mscz");
    std::fs::write(&input, &mscz).expect("écriture du .mscz");

    let output = binary()
        .arg(&input)
        .args(["--to", "musicxml", "--encoding-date", "2026-11-17"])
        .output()
        .expect("exécution");
    assert!(output.status.success(), "{:?}", output.stderr);

    let options = scoretk::ConvertOptions {
        format: scoretk::OutputFormat::MusicXml,
        export: scoretk_musicxml_export::ExportOptions {
            encoding_date: "2026-11-17".to_owned(),
            ..scoretk_musicxml_export::ExportOptions::default()
        },
    };
    let reference = scoretk::convert(&mscx, &options).expect("scoretk_core");

    assert_eq!(output.stdout, reference);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn entree_et_sortie_standard_avec_from_et_to() {
    let mscx = std::fs::read(corpus("dynamics.mscx")).expect("corpus");

    let mut child = binary()
        .args(["-", "--from", "mscx", "--to", "musicxml"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("lancement");
    std::io::Write::write_all(child.stdin.as_mut().expect("stdin"), &mscx).expect("écriture stdin");
    let output = child.wait_with_output().expect("attente");

    assert!(output.status.success(), "{:?}", output.stderr);
    let text = String::from_utf8(output.stdout).expect("UTF-8");
    assert!(text.contains("<score-partwise"));
}

#[test]
fn sortie_mxl_par_extension() {
    let dir = temp_dir();
    let output_path = dir.join("partition.mxl");
    let output = binary()
        .arg(corpus("dynamics.mscx"))
        .arg("-o")
        .arg(&output_path)
        .args(["--encoding-date", "2026-11-17"])
        .output()
        .expect("exécution");
    assert!(output.status.success(), "{:?}", output.stderr);

    let bytes = std::fs::read(&output_path).expect(".mxl");
    assert_eq!(bytes.get(..4), Some(b"PK\x03\x04".as_slice()));

    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("archive");
    assert!(archive.by_name("META-INF/container.xml").is_ok());
    assert!(archive.by_name("score.xml").is_ok());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn entree_standard_sans_from_echoue() {
    let output = binary()
        .args(["-", "--to", "musicxml"])
        .stdin(Stdio::null())
        .output()
        .expect("exécution");
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).expect("UTF-8");
    assert!(stderr.contains("--from"), "{stderr}");
}

#[test]
fn sortie_standard_sans_to_echoue() {
    let output = binary()
        .arg(corpus("dynamics.mscx"))
        .output()
        .expect("exécution");
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).expect("UTF-8");
    assert!(stderr.contains("--to"), "{stderr}");
}

#[test]
fn extension_de_sortie_inconnue_echoue() {
    let output = binary()
        .arg(corpus("dynamics.mscx"))
        .arg("-o")
        .arg(Path::new("/tmp/scoretk-sortie.pdf"))
        .output()
        .expect("exécution");
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).expect("UTF-8");
    assert!(stderr.contains("extension de sortie"), "{stderr}");
}

#[test]
fn entree_mxl_invalide_echoue_explicitement() {
    // Contenu `.mscx` déclaré `.mxl` : l'archive est invalide et la conversion
    // doit échouer explicitement au lieu de produire une sortie vide.
    let output = binary()
        .arg(corpus("dynamics.mscx"))
        .args(["--from", "mxl"])
        .arg("-o")
        .arg(Path::new("/tmp/scoretk-sortie.abc"))
        .output()
        .expect("exécution");
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).expect("UTF-8");
    assert!(stderr.contains("conteneur .mxl"), "{stderr}");
}

fn mscz_from_mscx(mscx: &[u8]) -> Vec<u8> {
    use std::io::{Cursor, Write};

    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    let options = SimpleFileOptions::default().last_modified_time(zip::DateTime::default());
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    writer
        .start_file("META-INF/container.xml", options)
        .expect("container.xml");
    writer
        .write_all(
            br#"<container><rootfiles><rootfile full-path="score.mscx"/></rootfiles></container>"#,
        )
        .expect("contenu container.xml");
    writer
        .start_file("score.mscx", options)
        .expect("score.mscx");
    writer.write_all(mscx).expect("contenu .mscx");
    writer.finish().expect("archive").into_inner()
}

#[test]
fn mscx_vers_lilypond() {
    let sortie = Path::new("/tmp/scoretk-cli-sortie.ly");
    let output = binary()
        .arg(corpus("dynamics.mscx"))
        .arg("-o")
        .arg(sortie)
        .output()
        .expect("exécution");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let texte = std::fs::read_to_string(sortie).expect("sortie LilyPond");
    assert!(texte.starts_with("\\version \"2.24.0\"\n"), "{texte}");
    assert!(texte.contains("= \\fixed c' {"), "{texte}");
    assert!(!texte.contains("\\relative"), "{texte}");
    let _ = std::fs::remove_file(sortie);
}

#[test]
fn mscx_ecrit_et_relu_donne_le_meme_musicxml() {
    let dir = temp_dir();
    let written = dir.join("copie.mscx");
    let direct = dir.join("direct.musicxml");
    let relu = dir.join("relu.musicxml");

    let output = binary()
        .arg(corpus("dynamics.mscx"))
        .arg("-o")
        .arg(&written)
        .output()
        .expect("exécution");
    assert!(output.status.success(), "{:?}", output.stderr);
    let text = std::fs::read_to_string(&written).expect("sortie .mscx");
    assert!(text.contains("<museScore version=\"4.70\">"), "{text}");

    let export = |input: &Path, output: &Path| {
        let status = binary()
            .arg(input)
            .args(["--to", "musicxml", "--encoding-date", "2026-11-17"])
            .arg("-o")
            .arg(output)
            .status()
            .expect("exécution");
        assert!(status.success());
        std::fs::read(output).expect("sortie MusicXML")
    };
    let expected = export(&corpus("dynamics.mscx"), &direct);
    let actual = export(&written, &relu);
    assert_eq!(
        expected, actual,
        "l'aller-retour .mscx doit donner le même MusicXML"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn mscz_ecrit_et_relu_par_scoretk_core() {
    let dir = temp_dir();
    let written = dir.join("copie.mscz");
    let output = binary()
        .arg(corpus("hairpin_simple.mscx"))
        .arg("-o")
        .arg(&written)
        .output()
        .expect("exécution");
    assert!(output.status.success(), "{:?}", output.stderr);

    let archive = std::fs::read(&written).expect("sortie .mscz");
    let container =
        scoretk_musescore_import::MsczContainer::from_bytes(&archive).expect("conteneur .mscz");
    assert_eq!(container.version().expect("version").to_string(), "4.70");
    assert_eq!(container.main_mscx_name(), "score.mscx");
    let score = scoretk_musescore_import::read::read_score(&container).expect("relecture");
    let options = scoretk_musicxml_export::ExportOptions {
        encoding_date: "2026-11-17".to_owned(),
        ..scoretk_musicxml_export::ExportOptions::default()
    };
    let xml = scoretk_musicxml_export::export_musicxml_with(&score, &options).expect("export");
    assert!(xml.contains("<score-partwise"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn musicxml_vers_mscx() {
    let dir = temp_dir();
    let written = dir.join("depuis-musicxml.mscx");
    let output = binary()
        .arg(corpus("dynamics.ref.musicxml"))
        .arg("-o")
        .arg(&written)
        .output()
        .expect("exécution");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let text = std::fs::read_to_string(&written).expect("sortie .mscx");
    assert!(text.contains("<museScore version=\"4.70\">"), "{text}");
    assert!(text.contains("<Note>"), "{text}");

    // Le `.mscx` écrit se relit et s'exporte en MusicXML.
    let exporte = dir.join("relu.musicxml");
    let status = binary()
        .arg(&written)
        .args(["--to", "musicxml", "--encoding-date", "2026-11-17"])
        .arg("-o")
        .arg(&exporte)
        .status()
        .expect("exécution");
    assert!(status.success());
    let xml = std::fs::read_to_string(&exporte).expect("sortie MusicXML");
    assert!(xml.contains("<score-partwise"), "{xml}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn musicxml_vers_lilypond() {
    let dir = temp_dir();
    let written = dir.join("depuis-musicxml.ly");
    let output = binary()
        .arg(corpus("dynamics.ref.musicxml"))
        .arg("-o")
        .arg(&written)
        .output()
        .expect("exécution");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let texte = std::fs::read_to_string(&written).expect("sortie LilyPond");
    assert!(texte.starts_with("\\version \"2.24.0\"\n"), "{texte}");
    assert!(texte.contains("= \\fixed c' {"), "{texte}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn mscx_vers_midi() {
    let dir = temp_dir();
    let written = dir.join("depuis-mscx.mid");
    let output = binary()
        .arg(corpus("dynamics.mscx"))
        .arg("-o")
        .arg(&written)
        .output()
        .expect("exécution");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let bytes = std::fs::read(&written).expect("sortie MIDI");
    assert_eq!(bytes.get(..4), Some(b"MThd".as_slice()));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn midi_vers_musicxml() {
    let dir = temp_dir();
    let written = dir.join("depuis-midi.musicxml");
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/corpus/midi/v4/dynamics.ref.mid");
    let output = binary()
        .arg(&source)
        .arg("-o")
        .arg(&written)
        .output()
        .expect("exécution");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = std::fs::read_to_string(&written).expect("sortie MusicXML");
    assert!(text.contains("<score-partwise"), "{text}");
    assert!(text.contains("<step>D</step>"), "{text}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn musicxml_vers_midi() {
    let dir = temp_dir();
    let written = dir.join("depuis-musicxml.mid");
    let output = binary()
        .arg(corpus("dynamics.ref.musicxml"))
        .arg("-o")
        .arg(&written)
        .output()
        .expect("exécution");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let bytes = std::fs::read(&written).expect("sortie MIDI");
    assert_eq!(bytes.get(..4), Some(b"MThd".as_slice()));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn no_expand_repeats_raccourcit_le_midi() {
    // `repeat65` porte de vraies reprises (deux voltas et un saut) : le MIDI
    // déroulé est nécessairement plus long que le MIDI « à plat ».
    let with_repeats = binary()
        .arg(corpus("repeat65.mscx"))
        .args(["--to", "midi"])
        .output()
        .expect("exécution");
    assert!(
        with_repeats.status.success(),
        "{}",
        String::from_utf8_lossy(&with_repeats.stderr)
    );

    let without_repeats = binary()
        .arg(corpus("repeat65.mscx"))
        .args(["--to", "midi", "--no-expand-repeats"])
        .output()
        .expect("exécution");
    assert!(
        without_repeats.status.success(),
        "{}",
        String::from_utf8_lossy(&without_repeats.stderr)
    );

    assert_eq!(
        with_repeats.stdout.get(..4),
        Some(b"MThd".as_slice()),
        "sortie MIDI attendue"
    );
    assert!(
        with_repeats.stdout.len() > without_repeats.stdout.len(),
        "--no-expand-repeats devrait raccourcir le MIDI ({} vs {} octets)",
        without_repeats.stdout.len(),
        with_repeats.stdout.len()
    );
}

#[test]
fn version_non_prise_en_charge_code_3() {
    // MuseScore 1.14 : `read114` n'est pas porté. Ce n'est pas une régression
    // de lecture : le code 3 permet aux oracles d'exclure le fichier de leur
    // numérateur et de leur dénominateur.
    let dir = temp_dir();
    let input = dir.join("ancien.mscx");
    std::fs::write(
        &input,
        r#"<museScore version="1.14"><Score><Staff id="1"/></Score></museScore>"#,
    )
    .expect("écriture du .mscx");
    let output = binary()
        .arg(&input)
        .args(["--to", "musicxml"])
        .output()
        .expect("exécution");
    assert_eq!(
        output.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8(output.stderr).expect("UTF-8");
    assert!(stderr.contains("non prise en charge"), "{stderr}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn erreur_de_lecture_reste_un_echec_ordinaire() {
    // Un XML tronqué n'est pas « non pris en charge » : il garde le code 1,
    // sinon une régression du lecteur serait exclue silencieusement.
    let dir = temp_dir();
    let input = dir.join("casse.mscx");
    std::fs::write(&input, r#"<museScore version="4.00"><Score>"#).expect("écriture");
    let output = binary()
        .arg(&input)
        .args(["--to", "musicxml"])
        .output()
        .expect("exécution");
    assert_eq!(
        output.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn verovio_lyric_size_est_en_unites_de_demi_portee() {
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/corpus/v3/layout_elements.mscx");
    let svg = |extra: &[&str]| -> String {
        let output = binary()
            .arg(&file)
            .args([
                "--to",
                "svg",
                "--page-width-px",
                "800",
                "--page-height-px",
                "600",
                "--verovio-units",
            ])
            .args(extra)
            .output()
            .expect("exécution");
        assert!(output.status.success(), "{:?}", output.stderr);
        String::from_utf8(output.stdout).expect("UTF-8")
    };
    // Le chemin par défaut et l'ancien `--lyric-size` restent identiques.
    assert_eq!(svg(&[]), svg(&["--lyric-size", "4.5"]));
    // L'unité MEI de Verovio n'est pas notre style 10 pt : le SVG change.
    let verovio = svg(&["--verovio-lyric-size", "4.5"]);
    assert_ne!(verovio, svg(&["--lyric-size", "4.5"]));
    assert_ne!(verovio, svg(&["--verovio-lyric-size", "9.0"]));
}

#[test]
fn aide_documente_les_codes_de_sortie() {
    let output = binary().arg("--help").output().expect("exécution");
    assert!(output.status.success());
    let texte = String::from_utf8(output.stdout).expect("UTF-8");
    assert!(texte.contains("Codes de sortie"), "{texte}");
    assert!(texte.contains("non prise en charge"), "{texte}");
}

/// A minimal MusicXML score of one whole note, with `before` preceding it.
fn one_note_musicxml(before: &str, after: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list>
  <part id="P1"><measure number="1">
    <attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time>
      <clef><sign>G</sign><line>2</line></clef></attributes>
    {before}<note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><type>whole</type></note>{after}
  </measure></part>
</score-partwise>"#
    )
}

#[test]
fn elements_non_graves_resumes_sur_la_sortie_d_erreur() {
    let dir = temp_dir();
    // A chord line (`scoop`) is engraved now; a curlew fermata is still
    // reported as omitted.
    let curlew = one_note_musicxml("", "").replace(
        "<type>whole</type>",
        "<type>whole</type><notations><fermata>curlew</fermata></notations>",
    );
    let cases = [
        (curlew, "scoretk : éléments non gravés : 1 fermata\n"),
        (one_note_musicxml("", ""), ""),
    ];
    for (number, (source, expected)) in cases.iter().enumerate() {
        let input = dir.join(format!("{number}.musicxml"));
        std::fs::write(&input, source).expect("écriture");
        for mode in [&["--to", "svg"][..], &["--layout-json"][..]] {
            let output = binary().arg(&input).args(mode).output().expect("exécution");
            assert!(output.status.success(), "{:?}", output.stderr);
            assert!(!output.stdout.is_empty());
            assert_eq!(String::from_utf8_lossy(&output.stderr), *expected);
        }
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn options_svg_contours_et_un_fichier_par_systeme() {
    let dir = temp_dir();
    let input = corpus("copypastesymbollist-lyrics.mscx");
    let run = |args: &[&str], output: &Path| {
        let status = binary()
            .arg(&input)
            .args(args)
            .arg("-o")
            .arg(output)
            .stderr(Stdio::null())
            .status()
            .expect("exécution");
        status.code()
    };

    let page = dir.join("page.svg");
    assert_eq!(run(&[], &page), Some(0));
    let text = std::fs::read_to_string(&page).expect("page");
    assert!(text.contains("<text class=\"Lyrics\""), "pas de paroles");

    let outlines = dir.join("contours.svg");
    let args = ["--svg-outlines", "--svg-no-background"];
    assert_eq!(run(&args, &outlines), Some(0));
    let text = std::fs::read_to_string(&outlines).expect("contours");
    assert!(!text.contains("<text"), "{text}");
    assert!(text.contains("<path class=\"Lyrics\""));
    assert!(!text.contains("class=\"Page\""));

    // Une page étroite et basse : plusieurs systèmes sur plusieurs pages.
    let args = [
        "--svg-systems",
        "--svg-outlines",
        "--page-width-px",
        "300",
        "--page-height-px",
        "300",
    ];
    assert_eq!(run(&args, &dir.join("x.svg")), Some(0));
    let mut count = 0;
    while let Ok(text) = std::fs::read_to_string(dir.join(format!("x-{}.svg", count + 1))) {
        assert!(!text.contains("<text"));
        assert!(text.contains("data-staff-top="));
        count += 1;
    }
    assert!(count > 1, "{count} système(s)");
    assert!(!dir.join("x.svg").exists());

    let stdout = binary()
        .arg(&input)
        .args(args)
        .args(["--to", "svg"])
        .output()
        .expect("exécution");
    assert_eq!(stdout.status.code(), Some(2));
    assert!(stdout.stdout.is_empty());

    for option in ["--svg-outlines", "--svg-no-background", "--svg-systems"] {
        assert_eq!(run(&[option], &dir.join("x.musicxml")), Some(2), "{option}");
    }
    std::fs::remove_dir_all(&dir).ok();
}
