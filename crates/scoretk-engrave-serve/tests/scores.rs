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

//! `scores <path>` et `set ly-score <n>|auto` du protocole de gravure.

use std::cell::RefCell;
use std::io::Write;
use std::rc::Rc;

use scoretk_engrave_serve::Server;

const SOURCE: &str = r#"\version "2.24.0"
\score {
  << \new Staff { \fixed c' { c4 d e f } }
     \new Staff { \fixed c { c4 d e f } } >>
  \layout { }
}
\score { \new Staff { \fixed c' { g4 a b c' } } \midi { } }
"#;

/// Writer partagé pour récupérer les réponses d'un `Server` en mémoire.
#[derive(Clone, Default)]
struct Shared(Rc<RefCell<Vec<u8>>>);

impl Write for Shared {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn fixture() -> &'static str {
    // Written once: tests run in parallel, and rewriting the file while
    // another test reads it truncated it (flaky `scores` test).
    static PATH: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    PATH.get_or_init(|| {
        let path = "/tmp/scoretk-serve-ly-choix.ly";
        std::fs::write(path, SOURCE).expect("fixture");
        path
    })
}

fn dialogue(commands: &[&str]) -> String {
    let output = Shared::default();
    let mut server = Server::new(output.clone());
    for command in commands {
        assert!(
            server.handle_line(command).expect("command"),
            "quit in {commands:?}"
        );
    }
    let bytes = output.0.borrow().clone();
    String::from_utf8(bytes).expect("UTF-8")
}

fn part_count(reply: &str) -> usize {
    let header = reply
        .lines()
        .rev()
        .find(|line| line.starts_with("ok "))
        .expect("ok reply");
    header[3..].parse().expect("part count")
}

#[test]
fn scores_lists_candidates_and_marks_the_recommendation() {
    let text = dialogue(&[&format!("scores {}", fixture())]);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "ok 2", "{text}");
    assert_eq!(lines.len(), 3, "{text}");
    assert!(lines[1].starts_with(" 0 * "), "{text}");
    assert!(lines[1].contains("staves=2"), "{text}");
    assert!(lines[2].contains("flags=midi-only"), "{text}");
    assert!(!lines[2].contains('*'), "{text}");
}

#[test]
fn set_ly_score_selects_a_candidate_for_the_next_open() {
    let path = fixture();
    let plain = dialogue(&[&format!("open 600 800 {path}"), "parts"]);
    assert_eq!(part_count(&plain), 2, "{plain}");

    let selected = dialogue(&["set ly-score 1", &format!("open 600 800 {path}"), "parts"]);
    assert_eq!(part_count(&selected), 1, "{selected}");

    let auto = dialogue(&[
        "set ly-score 1",
        "set ly-score auto",
        &format!("open 600 800 {path}"),
        "parts",
    ]);
    assert_eq!(part_count(&auto), 2, "{auto}");
}

#[test]
fn invalid_ly_score_replies_are_explicit_and_change_nothing() {
    let path = fixture();
    let text = dialogue(&[
        "set ly-score nope",
        &format!("open 600 800 {path}"),
        "parts",
    ]);
    assert!(text.starts_with("err invalid set value\n"), "{text}");
    assert_eq!(part_count(&text), 2, "{text}");

    let text = dialogue(&[&format!("scores {path}/absent.ly")]);
    assert!(text.starts_with("err cannot read "), "{text}");
}
