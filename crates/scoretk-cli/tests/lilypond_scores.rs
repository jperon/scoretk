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

//! `--ly-list-scores` et `--ly-score` sur un fichier à deux `\book`.
//! Fixture réduite de la structure d'`Encantada.ly`, sans copier la partition
//! de l'utilisateur.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

const SOURCE: &str = r#"
\version "2.22.2"
\header { title = "Choix" }
\book {
    \header { bookOutputSuffix = "piano" }
    \score {
        << \new Staff { \fixed c' { c'4 d' e' f' } }
           \new Staff { \fixed c { c4 d e f } } >>
        \header { piece = "Deux portées" }
        \layout { }
    }
    \score {
        \transpose c d \unfoldRepeats
        << \new Staff { \fixed c' { c'4 d' e' f' } }
           \new Staff { \fixed c { c4 d e f } } >>
        \midi { }
    }
}
\book {
    \header { bookOutputSuffix = "voice" title = "Second livre" }
    \score {
        \new Staff { \fixed c' { g'4 a' b' c'' } }
        \header { piece = "Une portée" }
        \layout { }
    }
    \score { \new Staff { \fixed c' { g'4 a' b' c'' } } \midi { } }
}
"#;

fn fixture() -> &'static Path {
    // Written once per process: tests run in parallel, and rewriting the file
    // while another test reads it truncated it.
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| {
        let name = format!("scoretk-cli-ly-choix-{}.ly", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, SOURCE).expect("entrée");
        path
    })
}

fn binary() -> Command {
    Command::new(env!("CARGO_BIN_EXE_scoretk"))
}

#[test]
fn ly_list_scores_marks_the_recommendation() {
    let output = binary()
        .arg(fixture())
        .arg("--ly-list-scores")
        .output()
        .expect("exécution");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).expect("UTF-8");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 5, "{text}");
    assert!(lines[0].starts_with(" 0 * "), "{text}");
    assert!(lines[0].contains("staves=2"), "{text}");
    assert!(lines[0].contains("suffix=\"piano\""), "{text}");
    assert!(
        lines[1].contains("flags=midi-only,unfold-repeats,transpose"),
        "{text}"
    );
    assert!(lines[2].contains("title=\"Second livre\""), "{text}");
    assert_eq!(lines[4], "recommandation : 0");
}

#[test]
fn ly_score_reads_another_candidate() {
    let path = fixture();
    let output = binary()
        .arg(path)
        .args(["--ly-score", "2", "--to", "musicxml"])
        .arg("-o")
        .arg("-")
        .output()
        .expect("exécution");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).expect("UTF-8");
    assert_eq!(first_step(&text), "G", "{text}");

    let output = binary()
        .arg(path)
        .args(["--to", "musicxml"])
        .arg("-o")
        .arg("-")
        .output()
        .expect("exécution");
    let text = String::from_utf8(output.stdout).expect("UTF-8");
    assert_eq!(first_step(&text), "C", "défaut : la gravure");
}

/// Première hauteur du MusicXML produit.
fn first_step(text: &str) -> &str {
    text.split("<step>")
        .nth(1)
        .and_then(|tail| tail.split("</step>").next())
        .expect("<step>")
}

#[test]
fn ly_score_rejects_an_unknown_index() {
    let output = binary()
        .arg(fixture())
        .args(["--ly-score", "9", "--to", "musicxml"])
        .arg("-o")
        .arg("-")
        .output()
        .expect("exécution");
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).expect("UTF-8");
    assert!(stderr.contains("hors limites"), "{stderr}");
}
