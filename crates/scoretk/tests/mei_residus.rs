// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : tests réduits des pertes restantes de
// l'aller-retour MEI (bilan `docs/agents/mei-bilan.md` §7). Rédigé en Rust en
// 2026, sans code C++ distribué.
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

use std::collections::HashSet;

use scoretk::model::inventory::{
    compare, compare_with_kinds, inventory, InventoryItem, LayerInventory,
};
use scoretk::model::{
    BarLine, BarLineType, ChordRest, ChordRestKind, Duration, DurationType, Fraction, Layers,
    Measure, Part, Score, Segment, SegmentItem, SegmentType, StaffId, Track, TremoloKind,
};
use scoretk::{read, write, Format, Options};

/// Normalisation de la mesure, pas de l'export (`mei-bilan.md` §2 et §7).
///
/// Une armure ou une mesure est une propriété de la **portée**, pas de la
/// voix : MEI 5.1 la porte sur `<scoreDef>`/`<staffDef>` (`@keysig` : RNG
/// `mei-all-5.1.rng:20980` ; `@meter.count`/`@meter.unit`/`@meter.sym` :
/// `:21671`, `:21681`, `:21691` ; `format-ref/mei.md` §4). Le lecteur
/// LilyPond crée une signature par voix : compter les deux comme deux faits
/// sur-représente la source. Une transposition de lecture `chromatic: 0` est
/// l'identité : `att.transposition` ne porte que l'intervalle
/// écrit → sonant (`mei-all-5.1.rng:23262-23274`, `format-ref/mei.md` §4),
/// il n'existe pas d'attribut MEI « lecture seule », et un écart nul ne
/// change aucune hauteur.
fn normalized(inv: &LayerInventory) -> LayerInventory {
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    for item in &inv.items {
        let key = (
            item.layer.bits(),
            format!("{:?}", item.tick),
            item.staff,
            item.kind,
            item.value.clone(),
        );
        let signature = matches!(item.kind, "key-sig" | "time-sig");
        let identity = is_identity_playback(item);
        if (signature && !seen.insert(key)) || identity {
            continue;
        }
        items.push(item.clone());
    }
    LayerInventory { items }
}

fn is_identity_playback(item: &InventoryItem) -> bool {
    item.kind == "playback-transposition" && item.value.contains("chromatic: 0")
}

/// Deux voix sur une même portée, chacune avec sa propre signature : le
/// lecteur LilyPond crée donc deux `key-sig`/`time-sig` au même tick et sur la
/// même portée. Les deux `\score` (gravure et MIDI) ont le même `\transpose`,
/// ce qui donne une transposition de lecture `chromatic: 0` (identité).
const TWO_VOICES: &str = r#"\version "2.24.0"
musique = {
  <<
    \new Staff = "sa" <<
      \new Voice = "s" { \key c \major \time 3/4 c4 d e }
      \new Voice = "a" { \key c \major \time 3/4 c4 d e }
    >>
  >>
}
\score { \transpose g e \musique \layout { } }
\score { \transpose g e \unfoldRepeats \musique \midi { } }
"#;

/// `\repeat tremolo` porte deux genres `Start`/`Stop` sur les deux accords
/// d'une même mesure. Le modèle LilyPond ne pose pas le drapeau
/// `tremolo_two_chord`, mais le genre suffit à distinguer le trémolo à deux
/// accords du trémolo simple.
const TWO_NOTE_TREMOLO: &str = r#"\version "2.24.0"
\score {
  \fixed c' {
    \time 4/4
    \repeat tremolo 4 { c'8 e'8 }
  }
}
"#;

/// Un n-olet extérieur dont le premier événement est dans un n-olet
/// imbriqué : `base_len` vient de la première note, mais `len` est la portée
/// réelle du n-olet en ticks absolus (déjà mise à l'échelle par le parent).
const NESTED_TUPLETS: &str = r#"\version "2.24.0"
\score {
  \fixed c' {
    \time 2/4
    \tuplet 3/2 {
      \tuplet 5/4 { c'16 d'16 e'16 f'16 g'16 }
      a'4 b'4
    }
  }
}
"#;

/// Trois couplets dont le dernier est un refrain : le libellé « R. » est un
/// fait du modèle (`Lyrics::stanza`), distinct du rang du couplet.
const STANZA_LABELS: &str = r#"\version "2.24.0"
\score {
  <<
    \new Staff <<
      \new Voice = "v" \fixed c' { \time 4/4 c'4 d'4 e'4 f'4 }
    >>
    \new Lyrics \lyricsto "v" { \set stanza = "1." la la la la }
    \new Lyrics \lyricsto "v" { \set stanza = "3." li li li li }
    \new Lyrics \lyricsto "v" { \set stanza = "R." lu lu lu lu }
  >>
}
"#;

/// Groupe nommé portant deux portées elles-mêmes nommées : MEI 5.1 porte le
/// nom du groupe sur `<staffGrp><label>` et les noms de portée sur
/// `<staffDef><label>`/`<labelAbbr>` (`mei-all-5.1.rng`, `mei_staffGrp`,
/// `mei_staffDef`).
const NAMED_STAVES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<mei xmlns="http://www.music-encoding.org/ns/mei" meiversion="5.1">
  <music><body><mdiv><score>
    <scoreDef>
      <staffGrp>
        <label>Chœur</label><labelAbbr>Ch.</labelAbbr>
        <staffDef n="1" lines="5" meter.count="4" meter.unit="4">
          <label>Soprano</label><labelAbbr>S.</labelAbbr>
          <clef shape="G" line="2"/>
        </staffDef>
        <staffDef n="2" lines="5" meter.count="4" meter.unit="4">
          <label>Alto</label><labelAbbr>A.</labelAbbr>
          <clef shape="G" line="2"/>
        </staffDef>
      </staffGrp>
    </scoreDef>
    <section>
      <measure n="1">
        <staff n="1"><layer n="1"><note dur="4" pname="c" oct="4"/></layer></staff>
        <staff n="2"><layer n="1"><note dur="4" pname="e" oct="4"/></layer></staff>
      </measure>
    </section>
  </score></mdiv></body></music>
</mei>
"#;

/// Même cas, avec un `<staffGrp>` de partie nommé entre le groupe et les
/// portées : c'est la forme écrite par scoretk, où le nom du groupe englobant
/// ne doit pas devenir une partie vide.
const NESTED_NAMES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<mei xmlns="http://www.music-encoding.org/ns/mei" meiversion="5.1">
  <music><body><mdiv><score>
    <scoreDef><staffGrp>
      <label>Chœur</label><labelAbbr>Ch.</labelAbbr>
      <staffGrp>
        <label>Flute 1</label><labelAbbr>Fl. 1</labelAbbr>
        <staffDef n="1" lines="5" meter.count="4" meter.unit="4">
          <label>Soprano</label><labelAbbr>S.</labelAbbr>
          <clef shape="G" line="2"/>
        </staffDef>
        <staffDef n="2" lines="5" meter.count="4" meter.unit="4">
          <label>Alto</label><labelAbbr>A.</labelAbbr>
          <clef shape="G" line="2"/>
        </staffDef>
      </staffGrp>
    </staffGrp></scoreDef>
    <section><measure n="1">
      <staff n="1"><layer n="1"><note dur="4" pname="c" oct="4"/></layer></staff>
      <staff n="2"><layer n="1"><note dur="4" pname="e" oct="4"/></layer></staff>
    </measure></section>
  </score></mdiv></body></music>
</mei>
"#;

/// Toutes les syllabes d'un texte donné, avec leur étiquette de couplet.
fn stanza_of(score: &scoretk::model::Score, text: &str) -> Vec<Option<String>> {
    let mut found = Vec::new();
    for measure in &score.measures {
        for segment in &measure.segments {
            for (_, item) in segment.iter_elements() {
                if let Some(chord_rest) = item.as_chord_rest() {
                    for lyric in &chord_rest.lyrics {
                        if lyric.text == text {
                            found.push(lyric.stanza.clone());
                        }
                    }
                }
            }
        }
    }
    found
}

#[test]
fn stanza_labels_cross_the_mei_round_trip() {
    let source = read(STANZA_LABELS.as_bytes(), Format::Ly).expect("lecture LilyPond");
    assert_eq!(
        stanza_of(&source, "lu").first(),
        Some(&Some("R.".to_owned()))
    );

    let mei = write(&source, Format::Mei, &Options::default()).expect("écriture MEI");
    let text = String::from_utf8(mei.clone()).expect("UTF-8 MEI");
    assert!(
        text.contains("<label>R.</label>"),
        "libellé de refrain absent du MEI : {text}"
    );
    let again = read(&mei, Format::Mei).expect("relecture MEI");
    let labels = stanza_of(&again, "lu");
    assert!(!labels.is_empty(), "paroles du refrain absentes");
    assert!(
        labels.iter().all(|label| label.as_deref() == Some("R.")),
        "libellé de refrain perdu à la relecture : {labels:?}"
    );

    // Le même fait traverse aussi MusicXML → MEI → modèle : `<lyric @name>`
    // est le porteur MusicXML du libellé.
    let xml = write(&source, Format::MusicXml, &Options::default()).expect("écriture MusicXML");
    let from_xml = read(&xml, Format::MusicXml).expect("lecture MusicXML");
    let mei = write(&from_xml, Format::Mei, &Options::default()).expect("écriture MEI");
    let again = read(&mei, Format::Mei).expect("relecture MEI");
    let labels = stanza_of(&again, "lu");
    assert!(
        !labels.is_empty() && labels.iter().all(|label| label.as_deref() == Some("R.")),
        "libellé perdu sur le chemin MusicXML → MEI : {labels:?}"
    );
}

#[test]
fn staff_and_group_names_cross_the_mei_round_trip() {
    let source = read(NAMED_STAVES.as_bytes(), Format::Mei).expect("lecture MEI");
    let names: Vec<_> = source
        .parts
        .iter()
        .map(|part| part.long_name.as_str())
        .collect();
    assert_eq!(
        names,
        ["Soprano", "Alto"],
        "noms de portée perdus : {names:?}"
    );
    assert!(source
        .parts
        .iter()
        .all(|part| part.group_name.as_deref() == Some("Chœur")
            && part.group_abbr.as_deref() == Some("Ch.")));

    let mei = write(&source, Format::Mei, &Options::default()).expect("écriture MEI");
    let text = String::from_utf8(mei.clone()).expect("UTF-8 MEI");
    for label in ["Chœur", "Soprano", "Alto"] {
        assert!(
            text.contains(&format!("<label>{label}</label>")),
            "libellé {label:?} absent du MEI : {text}"
        );
    }
    let again = read(&mei, Format::Mei).expect("relecture MEI");
    let names: Vec<_> = again
        .parts
        .iter()
        .map(|part| part.long_name.as_str())
        .collect();
    assert_eq!(
        names,
        ["Soprano", "Alto"],
        "noms de portée perdus : {names:?}"
    );
    assert!(again
        .parts
        .iter()
        .all(|part| part.group_name.as_deref() == Some("Chœur")));
}

#[test]
fn nested_group_names_do_not_create_an_empty_part() {
    let source = read(NESTED_NAMES.as_bytes(), Format::Mei).expect("lecture MEI");
    let names: Vec<_> = source
        .parts
        .iter()
        .map(|part| part.long_name.as_str())
        .collect();
    assert_eq!(
        names,
        ["Soprano", "Alto"],
        "parties reconstruites : {names:?}"
    );
    assert!(source
        .parts
        .iter()
        .all(|part| part.group_name.as_deref() == Some("Chœur")));

    let mei = write(&source, Format::Mei, &Options::default()).expect("écriture MEI");
    let again = read(&mei, Format::Mei).expect("relecture MEI");
    let names: Vec<_> = again
        .parts
        .iter()
        .map(|part| part.long_name.as_str())
        .collect();
    assert_eq!(
        names,
        ["Soprano", "Alto"],
        "parties après aller-retour : {names:?}"
    );
    assert!(again
        .parts
        .iter()
        .all(|part| part.group_name.as_deref() == Some("Chœur")));
}

#[test]
fn nested_tuplet_lengths_are_reconstructed_in_absolute_ticks() {
    let source = read(NESTED_TUPLETS.as_bytes(), Format::Ly).expect("lecture LilyPond");
    let mei = write(&source, Format::Mei, &Options::default()).expect("écriture MEI");
    let again = read(&mei, Format::Mei).expect("relecture MEI");
    let before = inventory(&source);
    let after = inventory(&again);
    let cov = compare_with_kinds(&before, &after, Layers::ALL, Some(&["tuplet"]));
    assert_eq!(cov.total.reference, 2);
    assert_eq!(cov.total.matched, 2, "{cov:?}");
}

#[test]
fn two_note_tremolo_keeps_its_start_and_stop_kinds() {
    let source = read(TWO_NOTE_TREMOLO.as_bytes(), Format::Ly).expect("lecture LilyPond");
    let mei = write(&source, Format::Mei, &Options::default()).expect("écriture MEI");
    let text = String::from_utf8(mei.clone()).expect("UTF-8 MEI");
    assert!(
        !text.contains("<bTrem>"),
        "trémolo à deux accords écrit en trémolo simple : {text}"
    );
    // MEI 5.1 : `mei_fTrem` porte exactement deux événements, écrits avec le
    // double de la valeur sonante, et `@unitdur` donne la figure jouée
    // (`mei-all-5.1.rng:10429`, `:9719` ; `cmn.html` §"Fingered tremolo").
    assert!(
        text.contains("<fTrem unitdur=\"32\">"),
        "porteur fTrem/unitdur absent : {text}"
    );
    assert!(
        !text.contains("mscore-tremolo-two-chord-"),
        "porteur privé redondant : {text}"
    );
    let ftrem = text
        .split("<fTrem")
        .nth(1)
        .expect("fTrem")
        .split("</fTrem>")
        .next()
        .expect("fin fTrem");
    assert_eq!(ftrem.matches("<note").count(), 2, "{ftrem}");
    assert_eq!(ftrem.matches("dur=\"4\"").count(), 2, "{ftrem}");

    let again = read(&mei, Format::Mei).expect("relecture MEI");
    let before = inventory(&source);
    let after = inventory(&again);
    assert_eq!(before.count_kind("tremolo"), 2);
    let cov = compare(&before, &after, Layers::ALL);
    assert_eq!(cov.total.reference - cov.total.matched, 0, "{cov:?}");
    let tremolos: Vec<_> = again.measures[0]
        .segments
        .iter()
        .filter_map(|segment| segment.element(Track::new(StaffId::from_index(0), 0)))
        .filter_map(|item| item.as_chord_rest())
        .filter_map(|cr| match &cr.kind {
            ChordRestKind::Chord(chord) => Some(chord),
            _ => None,
        })
        .collect();
    assert_eq!(tremolos.len(), 2, "deux accords sur la mesure");
    let marked: Vec<_> = tremolos
        .iter()
        .filter(|chord| chord.tremolo.is_some())
        .collect();
    assert_eq!(marked.len(), 2);
    assert!(marked.iter().all(|chord| chord.tremolo_two_chord));
    assert_eq!(marked[0].tremolo.unwrap().kind, TremoloKind::Start);
    assert_eq!(marked[1].tremolo.unwrap().kind, TremoloKind::Stop);
    // La durée écrite des accords reste une croche après division par deux.
    let durations: Vec<_> = again.measures[0]
        .segments
        .iter()
        .filter_map(|segment| segment.element(Track::new(StaffId::from_index(0), 0)))
        .filter_map(|item| item.as_chord_rest())
        .map(|cr| (cr.duration.kind, cr.duration.dots))
        .collect();
    assert_eq!(
        durations
            .iter()
            .filter(|(kind, dots)| *kind == DurationType::Eighth && *dots == 0)
            .count(),
        2,
        "{durations:?}"
    );
}

#[test]
fn morandi_signatures_are_one_fact_per_staff_after_normalization() {
    let source = read(TWO_VOICES.as_bytes(), Format::Ly).expect("lecture LilyPond");
    let mei = write(&source, Format::Mei, &Options::default()).expect("écriture MEI");
    let again = read(&mei, Format::Mei).expect("relecture MEI");

    let before = inventory(&source);
    let after = inventory(&again);
    assert_eq!(before.count_kind("key-sig"), 2);
    assert_eq!(before.count_kind("time-sig"), 2);
    assert_eq!(after.count_kind("key-sig"), 1);
    assert_eq!(after.count_kind("time-sig"), 1);
    assert!(before
        .items
        .iter()
        .any(|item| item.kind == "playback-transposition"
            && item.value == "PlaybackTransposition { chromatic: 0 }"));

    let raw = compare(&before, &after, Layers::ALL);
    assert_eq!(raw.total.reference - raw.total.matched, 3, "{raw:?}");
    // La mesure doit normaliser les signatures dupliquées par voix et
    // l'identité de transposition de lecture : ce ne sont pas des faits
    // musicaux supplémentaires que MEI devrait porter.
    let compared = compare(&normalized(&before), &normalized(&after), Layers::ALL);
    // 12 depuis la barre finale implicite de LilyPond portée sur la dernière
    // mesure : elle survit à l'aller-retour MEI comme fait `barline-end`.
    assert_eq!(compared.total.reference, 12);
    assert_eq!(
        compared.total.matched, compared.total.reference,
        "{compared:?}"
    );
}

/// Partition minimale avec une seule note, utilisée par les deux tests
/// suivants : elle suffit à faire écrire une couche MEI au writer.
fn one_note_score(part_name: &str, instrument_id: &str, program: u8) -> Score {
    let mut score = Score::new();
    let mut part = Part::new(part_name, "");
    part.instrument.id = instrument_id.to_owned();
    part.instrument.midi_program = Some(program);
    let part_id = score.add_part(part);
    let staff = score.add_staff(part_id);
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    let chord = ChordRest::chord(Duration::whole());
    segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(chord));
    measure.add_segment(segment);
    score.add_measure(measure);
    score
}

/// Les sept pertes `instrument` du corpus sont l'identifiant exact du
/// catalogue : `voice.vocals` (six fichiers) et `Klavier` (un fichier).
/// Le porteur MEI est l'attribut standard `@label` de `<instrDef>` (RNG
/// `mei_instrDef`, `mei_att.labelled.attributes` :20990-21000) : ni
/// `@midi.instrnum` ni le `<label>` lisible ne distinguent le catalogue
/// MuseScore d'un instrument GM de même programme.
#[test]
fn instrument_ids_survive_the_mei_round_trip() {
    for (name, id, program) in [("Voice", "voice.vocals", 52u8), ("Klavier", "Klavier", 0u8)] {
        let source = one_note_score(name, id, program);
        let mei = write(&source, Format::Mei, &Options::default()).expect("écriture MEI");
        let text = String::from_utf8(mei.clone()).expect("UTF-8 MEI");
        assert!(
            text.contains(&format!("label=\"{id}\"")),
            "identifiant {id:?} absent du MEI : {text}"
        );
        let again = read(&mei, Format::Mei).expect("relecture MEI");
        assert_eq!(again.parts[0].instrument.id, id, "{text}");
        let cov = compare_with_kinds(
            &inventory(&source),
            &inventory(&again),
            Layers::ALL,
            Some(&["instrument"]),
        );
        assert_eq!(cov.total.reference, 1, "{cov:?}");
        assert_eq!(cov.total.matched, 1, "{cov:?}");
    }
}

/// Deux pertes `barline` du corpus sont un segment `EndBarLine` de type
/// `EndRepeat` (ticks 3 et 2). `@right="rptend"` porte la barre de fin sur
/// la mesure, mais pas le segment ; un `<barLine form="rptend">` explicite
/// dans la couche est le porteur MEI 5.1 du segment (`mei_barLine`,
/// `data.BARRENDITION`).
#[test]
fn end_repeat_bar_line_segment_survives_the_mei_round_trip() {
    let mut source = one_note_score("Piano", "keyboard.piano", 0);
    let staff = source.staves[0].id;
    let tick = source.measures[0].end_tick();
    source.measures[0].end_bar_line = BarLineType::EndRepeat;
    let mut segment = Segment::new(SegmentType::EndBarLine, tick, 1);
    segment.set_element(
        Track::new(staff, 0),
        SegmentItem::BarLine(BarLine::new(BarLineType::EndRepeat)),
    );
    source.measures[0].add_segment(segment);

    let mei = write(&source, Format::Mei, &Options::default()).expect("écriture MEI");
    let text = String::from_utf8(mei.clone()).expect("UTF-8 MEI");
    assert!(
        text.contains("<barLine form=\"rptend\"/>"),
        "segment de fin de reprise absent du MEI : {text}"
    );
    let again = read(&mei, Format::Mei).expect("relecture MEI");
    let cov = compare_with_kinds(
        &inventory(&source),
        &inventory(&again),
        Layers::ALL,
        Some(&["barline", "barline-end"]),
    );
    assert_eq!(cov.total.reference, 2, "{cov:?}");
    assert_eq!(cov.total.matched, 2, "{cov:?}");
    let bars: Vec<_> = again.measures[0]
        .segments
        .iter()
        .filter(|segment| segment.kind == SegmentType::EndBarLine)
        .collect();
    assert_eq!(bars.len(), 1, "{bars:?}");
    assert!(matches!(
        bars[0].element(Track::new(staff, 0)),
        Some(SegmentItem::BarLine(bar)) if bar.kind == BarLineType::EndRepeat
    ));
}
