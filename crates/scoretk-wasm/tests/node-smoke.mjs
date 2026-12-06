/* SPDX-License-Identifier: GPL-3.0-only
 * Copyright (C) 2026 jperon
 *
 * This program is free software: you can redistribute it and/or modify it
 * under the terms of the GNU General Public License version 3 as published by
 * the Free Software Foundation.
 *
 * This program is distributed in the hope that it will be useful, but WITHOUT
 * ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or
 * FITNESS FOR A PARTICULAR PURPOSE. See the GNU General Public License for
 * more details.
 *
 * You should have received a copy of the GNU General Public License along with
 * this program. If not, see the LICENSE file at the root of this repository or
 * <https://www.gnu.org/licenses/gpl-3.0.html>.
 */

// Test de fumée du paquet WebAssembly de la façade scoretk, exécuté par Node.
//
//   nix build .#wasm
//   node crates/scoretk-wasm/tests/node-smoke.mjs
//
// Le test charge la variante ESM depuis `result/` (ou depuis SCORETK_PKG_DIR,
// utilisé par le check de flake) et fige la liste des douze formats annoncés.
// Les cas 22 à 25 couvrent l'option additive `includes` sur le lot CC0
// `tests/corpus/ly/alde-friezen/` (deux .ly qui partagent noaten.ily).

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = fileURLToPath(new URL('../../../', import.meta.url));
const pkgDir = process.env.SCORETK_PKG_DIR ?? join(root, 'result');
const corpus = process.env.SCORETK_CORPUS ?? join(root, 'tests', 'corpus');

const esmDir = join(pkgDir, 'esm');
const moduleUrl = pathToFileURL(join(esmDir, 'scoretk_wasm.js'));

// Node ne sait pas charger un .wasm comme module ESM : on compile les octets
// et on initialise le binding de façon synchrone, sans fetch.
const wasm = await import(moduleUrl.href);
wasm.initSync({
  module: new WebAssembly.Module(readFileSync(join(esmDir, 'scoretk_wasm_bg.wasm'))),
});

const decoder = new TextDecoder();
const read = (path) => new Uint8Array(readFileSync(join(corpus, path)));

function text(bytes) {
  return decoder.decode(bytes);
}

function startsWith(bytes, prefix) {
  return String.fromCharCode(...bytes.slice(0, prefix.length)) === prefix;
}

// Hauteurs des attaques MIDI (hors canal 10), pour comparer avec la référence
// LilyPond du lot alde-friezen. SMF format 1, avec status running.
function midiNotePitches(bytes) {
  let pos = 0;
  const u32 = () =>
    ((bytes[pos++] << 24) | (bytes[pos++] << 16) | (bytes[pos++] << 8) | bytes[pos++]);
  if (text(bytes.subarray(0, 4)) !== 'MThd') throw new Error('MIDI sans en-tête MThd');
  pos = 4;
  const headerLength = u32();
  pos += headerLength;
  const pitches = [];
  while (pos + 8 <= bytes.length) {
    if (text(bytes.subarray(pos, pos + 4)) !== 'MTrk') {
      throw new Error(`piste MIDI invalide à l'octet ${pos}`);
    }
    pos += 4;
    const trackLength = u32();
    const end = pos + trackLength;
    let running = 0;
    while (pos < end) {
      let byte;
      do {
        byte = bytes[pos++];
      } while (byte & 0x80);
      byte = bytes[pos++];
      if (byte & 0x80) running = byte;
      else pos--;
      const status = running;
      if (status === 0xff || status === 0xf0 || status === 0xf7) {
        if (status === 0xff) {
          const type = bytes[pos++];
          let length = 0;
          do {
            byte = bytes[pos++];
            length = (length << 7) | (byte & 0x7f);
          } while (byte & 0x80);
          pos += length;
          if (type === 0x2f) break;
        } else {
          let length = 0;
          do {
            byte = bytes[pos++];
            length = (length << 7) | (byte & 0x7f);
          } while (byte & 0x80);
          pos += length;
        }
      } else if ((status & 0xf0) === 0x90) {
        const pitch = bytes[pos++];
        const velocity = bytes[pos++];
        if (velocity > 0 && (status & 0x0f) !== 9) pitches.push(pitch);
      } else if ([0x80, 0xb0, 0xe0].includes(status & 0xf0)) {
        pos += 2;
      } else if ([0xc0, 0xd0].includes(status & 0xf0)) {
        pos += 1;
      } else {
        throw new Error(`statut MIDI inattendu ${status.toString(16)}`);
      }
    }
    pos = end;
  }
  return pitches;
}

// 1. version() suit package.json.
const identity = JSON.parse(readFileSync(join(pkgDir, 'package.json'), 'utf8'));
assert.equal(wasm.version(), identity.version, 'version() doit suivre package.json');

// 2. formats() fige les douze formats de conversion, dans l'ordre de la façade :
// capx est lisible et écrivable, mus et musx sont lisibles seulement.
const formats = wasm.formats();
assert.deepEqual(
  formats.map((format) => format.name),
  ['mscz', 'mscx', 'musicxml', 'mxl', 'mei', 'ly', 'abc', 'midi', 'gabc', 'capx', 'mus', 'musx'],
  'formats() doit décrire les douze formats de conversion',
);
for (const format of formats) {
  assert.equal(format.read, true, `${format.name} doit être lisible`);
  assert.equal(
    format.write,
    !['mus', 'musx'].includes(format.name),
    `${format.name} doit être écrivable (sauf mus et musx)`,
  );
}
const musicxmlFormat = formats.find((format) => format.name === 'musicxml');
assert.ok(musicxmlFormat.extensions.includes('musicxml'));
assert.ok(musicxmlFormat.extensions.includes('xml'));
assert.deepEqual(formats.find((format) => format.name === 'capx').extensions, ['capx']);
assert.deepEqual(formats.find((format) => format.name === 'musx').extensions, ['musx']);
assert.throws(
  () => wasm.convert(new Uint8Array(), { from: 'mscx', to: 'musx' }),
  /non pris en charge en écriture/,
  'musx doit rester non écrivable',
);

// 3. Détection d'un .mscx.
const mscx = read(join('v4', 'dynamics.mscx'));
assert.equal(wasm.detect(mscx), 'mscx');

// 4. Conversion par défaut (mscx -> musicxml), options d'encodage.
const xml = wasm.convert(mscx, { encodingDate: '2026-01-01', software: 'scoretk-test' });
assert.ok(xml instanceof Uint8Array, 'convert doit renvoyer un Uint8Array');
const xmlText = text(xml);
assert.ok(xmlText.startsWith('<?xml'), 'la sortie MusicXML doit commencer par <?xml');
assert.ok(xmlText.includes('<score-partwise'), 'la sortie doit être du MusicXML partwise');
assert.ok(xmlText.includes('2026-01-01'), 'encodingDate doit apparaître dans la sortie');
assert.ok(xmlText.includes('scoretk-test'), 'software doit apparaître dans la sortie');

// 5. Écriture MuseScore.
const mscxOut = text(wasm.convert(mscx, { from: 'mscx', to: 'mscx' }));
assert.ok(mscxOut.includes('<museScore'), 'la sortie .mscx doit contenir <museScore');

// 6. .mscz produit puis relu, puis conversion .mscz -> MIDI.
const mscz = wasm.convert(mscx, { to: 'mscz' });
assert.equal(wasm.detect(mscz), 'mscz');
const midiFromMscz = wasm.convert(mscz, { to: 'midi' });
assert.ok(startsWith(midiFromMscz, 'MThd'), 'la sortie MIDI doit commencer par MThd');

// 7-9. MusicXML de référence -> LilyPond, ABC et MIDI.
const musicxml = read(join('v4', 'dynamics.ref.musicxml'));
assert.equal(wasm.detect(musicxml), 'musicxml');
const ly = text(wasm.convert(musicxml, { to: 'ly' }));
assert.ok(ly.includes('\\version'), 'la sortie LilyPond doit contenir \\version');
assert.ok(ly.includes('\\score'), 'la sortie LilyPond doit contenir \\score');
const abc = text(wasm.convert(musicxml, { to: 'abc' }));
assert.ok(abc.includes('X:'), 'la sortie ABC doit contenir X:');
assert.ok(abc.includes('K:'), 'la sortie ABC doit contenir K:');
assert.ok(startsWith(wasm.convert(musicxml, { to: 'midi' }), 'MThd'));

// 10. Contenu inconnu : detect renvoie null.
const unknown = new Uint8Array([0xde, 0xad, 0xbe, 0xef]);
assert.equal(wasm.detect(unknown), null);

// 11-12. Formats inconnus : erreur explicite.
assert.throws(() => wasm.convert(mscx, { to: 'pdf' }), /format inconnu/);
assert.throws(() => wasm.convert(mscx, { from: 'pdf' }), /format inconnu/);

// 13. Entrée non reconnue sans `from` : erreur explicite.
assert.throws(() => wasm.convert(unknown), /non reconnu/);

// 14. ABC -> MusicXML.
const abcInput = read(join('abc', 'v4_dynamics.abc'));
assert.equal(wasm.detect(abcInput), 'abc');
assert.ok(text(wasm.convert(abcInput, { to: 'musicxml' })).includes('<score-partwise'));

// 15. LilyPond -> MusicXML.
const lyInput = read(join('ly', 'v4_dynamics.ly'));
assert.equal(wasm.detect(lyInput), 'ly');
assert.ok(text(wasm.convert(lyInput, { to: 'musicxml' })).includes('<score-partwise'));

// 16. convertWithTimeline : MusicXML identifié, MIDI et carte des temps.
const repeat = read(join('v4', 'repeat65.mscx'));
const playback = wasm.convertWithTimeline(repeat);
assert.ok(playback && typeof playback === 'object', 'convertWithTimeline doit renvoyer un objet');
for (const key of ['musicxml', 'midi', 'timeline']) {
  assert.ok(key in playback, `convertWithTimeline doit renvoyer ${key}`);
}
assert.ok(playback.musicxml instanceof Uint8Array, 'musicxml doit être un Uint8Array');
assert.ok(playback.midi instanceof Uint8Array, 'midi doit être un Uint8Array');

// 17. Le MusicXML porte id ET xml:id, avec la même valeur.
const playbackXml = text(playback.musicxml);
assert.ok(
  playbackXml.includes('id="p0-m0"') && playbackXml.includes('xml:id="p0-m0"'),
  'le MusicXML doit porter id et xml:id de mesure',
);
assert.ok(
  /<measure[^>]*\sid="p0-m0"[^>]*\sxml:id="p0-m0"/.test(playbackXml),
  'la mesure doit porter id et xml:id de même valeur',
);

// 18. Le MIDI est un SMF et la timeline est remplie.
assert.ok(startsWith(playback.midi, 'MThd'), 'le MIDI de playback doit commencer par MThd');
const timeline = playback.timeline;
assert.ok(Array.isArray(timeline.measures), 'timeline.measures doit être un tableau');
assert.ok(timeline.measures.length > 0, 'timeline.measures doit être non vide');
assert.equal(timeline.measures[0].tick, 0, 'la première mesure doit commencer au tick 0');
assert.equal(timeline.measures[0].timeUs, 0, 'la première mesure doit commencer au temps 0');
assert.ok(
  timeline.measures.every((measure) => measure.ordinal === measure.measure),
  'ordinal doit être l\'indice 0-basé de la mesure (égal à measure)',
);

// 19. Ticks de mesures strictement croissants et mesures rejouées.
for (let index = 1; index < timeline.measures.length; index += 1) {
  assert.ok(
    timeline.measures[index - 1].tick < timeline.measures[index].tick,
    'les ticks de mesures doivent être strictement croissants',
  );
}
const seen = new Set();
let repeatedMeasure = false;
for (const measure of timeline.measures) {
  if (seen.has(measure.xmlId)) {
    repeatedMeasure = true;
  }
  seen.add(measure.xmlId);
}
assert.ok(repeatedMeasure, 'au moins une mesure doit être rejouée (reprises)');

// 20. Sans déroulement des reprises, il y a moins de mesures jouées.
const flat = wasm.convertWithTimeline(repeat, { expandRepeats: false });
assert.ok(
  flat.timeline.measures.length < timeline.measures.length,
  'expandRepeats: false doit réduire le nombre de mesures jouées',
);

// 21. Les identifiants de notes de la timeline existent dans le MusicXML.
assert.ok(timeline.notes.length > 0, 'timeline.notes doit être non vide');
for (const note of timeline.notes) {
  assert.ok(
    playbackXml.includes(`id="${note.xmlId}"`),
    `l'identifiant de note ${note.xmlId} doit exister dans le MusicXML`,
  );
}

// 22-24. Lot alde-friezen : deux .ly partagent noaten.ily, et fideo.ly a un
// include absent (ly2video-events.ily) qui doit rester un avertissement.
const afDir = join('ly', 'alde-friezen');
const partituer = read(join(afDir, 'partituer.ly'));
const fideo = read(join(afDir, 'fideo.ly'));
const noaten = read(join(afDir, 'noaten.ily'));
const includes = { 'noaten.ily': noaten, 'fideo.ly': fideo };

// 22. Sans la nouvelle option, le comportement précédent est conservé.
const withoutIncludes = text(wasm.convert(partituer, { from: 'ly' }));
assert.ok(
  !withoutIncludes.includes('<pitch>'),
  'sans includes, le \\include non résolu ne doit pas produire de notes',
);

// 23. Avec includes, les notes sont là et le MIDI concorde avec la référence
// LilyPond du lot externe (séquence exacte de hauteurs d'attaques).
const withIncludes = text(wasm.convert(partituer, { from: 'ly', includes }));
assert.ok(withIncludes.includes('<pitch>'), 'avec includes, partituer.ly doit produire des notes');
const reference = midiNotePitches(read(join(afDir, 'partituer.ref.mid')));
assert.ok(reference.length > 0, 'la référence MIDI doit contenir des notes');
assert.deepEqual(
  midiNotePitches(wasm.convert(partituer, { from: 'ly', to: 'midi', includes })),
  reference,
  'les hauteurs MIDI doivent être exactement celles de la référence LilyPond',
);
// Le second .ly du dossier, lui aussi tributaire de noaten.ily, donne des notes.
assert.ok(
  text(wasm.convert(fideo, { from: 'ly', includes: { 'noaten.ily': noaten } })).includes('<pitch>'),
  'fideo.ly avec noaten.ily doit produire des notes malgré son include absent',
);

// 24. La même table fonctionne avec convertWithTimeline.
const afPlayback = wasm.convertWithTimeline(partituer, { from: 'ly', includes });
assert.ok(afPlayback.timeline.notes.length > 0, 'la timeline doit contenir les notes incluses');
assert.deepEqual(
  midiNotePitches(afPlayback.midi),
  reference,
  'le MIDI de playback doit concorder avec la référence LilyPond',
);

// 25. Un include dans un sous-dossier est résolu relativement au fichier
// incluant avant la racine (table `includes` à clés "sub/...").
const encoder = new TextEncoder();
const nested = encoder.encode(
  '\\version "2.24.0"\n\\include "sub/a.ily"\n{ \\a \\b e\'4 }\n',
);
const nestedXml = text(
  wasm.convert(nested, {
    from: 'ly',
    includes: {
      'sub/a.ily': encoder.encode('\\include "b.ily"\na = { c\'4 }'),
      'sub/b.ily': encoder.encode('b = { d\'4 }'),
    },
  }),
);
assert.equal(
  (nestedXml.match(/<pitch>/g) || []).length,
  3,
  'l\\include relatif à sub/ doit être résolu avant la racine',
);

// 25. convertDetailed : API additive, mêmes octets que convert et rapport.
assert.equal(typeof wasm.convertDetailed, 'function', 'convertDetailed doit être exposé');
const detailed = wasm.convertDetailed(mscx, { encodingDate: '2026-01-01', software: 'scoretk-test' });
assert.ok(detailed.bytes instanceof Uint8Array, 'convertDetailed doit renvoyer des octets');
assert.deepEqual(detailed.bytes, xml, 'convertDetailed doit produire les mêmes octets que convert');
assert.ok(Array.isArray(detailed.losses), 'convertDetailed doit renvoyer une liste de pertes');
for (const loss of detailed.losses) {
  for (const key of ['layer', 'item', 'tick', 'track']) {
    assert.ok(key in loss, `une perte doit porter ${key}`);
  }
}

// 26. Positions source GABC : unités UTF-16 depuis le début du fichier, dans
// l'identifiant MusicXML et dans la timeline (champs additifs).
const gabcSource = 'name:t;\n%%\n(c4) é(fgh)b(gixi) (::)\n';
const gabcPlayback = wasm.convertWithTimeline(encoder.encode(gabcSource), { from: 'gabc' });
assert.deepEqual(
  gabcPlayback.timeline.notes.map((note) => note.sourceOffset),
  [18, 19, 20, 24, 27],
  'sourceOffset pointe la lettre chantée, en unités UTF-16',
);
assert.deepEqual(
  gabcPlayback.timeline.notes.map((note) => note.sourceEnd),
  [19, 20, 21, 25, 28],
  'sourceEnd est la fin du jeton source',
);
const gabcXml = text(gabcPlayback.musicxml);
assert.ok(
  gabcXml.includes('id="m0-s0-v0-c0-n0-o18-e19"'),
  'la position source est exposée dans l\'identifiant MusicXML',
);
assert.equal(
  gabcPlayback.timeline.notes[0].xmlId,
  'm0-s0-v0-c0-n0-o18-e19',
  'l\'identifiant de la timeline est celui du MusicXML',
);
// L'alteration `x` de `gixi` ne produit aucune note et ne décale pas les
// positions des notes chantées suivantes.
assert.equal(gabcPlayback.timeline.notes.length, 5, 'une alteration n\'est pas une note');
const gabcModern = text(
  wasm.convert(encoder.encode(gabcSource), { from: 'gabc', gabcModernClef: true }),
);
assert.ok(gabcModern.includes('<sign>G</sign>'), 'gabcModernClef passe en clé de sol');
assert.ok(
  !gabcModern.includes('<staff-lines>4</staff-lines>'),
  'gabcModernClef affiche une portée à 5 lignes',
);

// 27. gabcNeumeSmufl : porteurs SMuFL additifs sur les neumes, absents sinon.
const gabcPlain = text(wasm.convert(encoder.encode(gabcSource), { from: 'gabc' }));
assert.ok(
  !gabcPlain.includes('smufl="'),
  'sans gabcNeumeSmufl, le MusicXML ne doit pas contenir d\'attribut smufl',
);
const gabcSmufl = text(
  wasm.convert(encoder.encode(gabcSource), { from: 'gabc', gabcNeumeSmufl: true }),
);
assert.ok(
  gabcSmufl.includes('smufl="'),
  'gabcNeumeSmufl doit ajouter des glyphes SMuFL aux neumes',
);

// 28. midiFullSupport : porteurs SMF standard (RP-026), absents par défaut.
const midiPlain = text(wasm.convert(mscx, { to: 'midi' }));
assert.ok(
  !midiPlain.includes('{#COMPOSER='),
  'sans midiFullSupport, le MIDI ne doit pas porter de balise RP-026',
);
const midiFull = text(wasm.convert(mscx, { to: 'midi', midiFullSupport: true }));
assert.ok(
  midiFull.includes('{#COMPOSER='),
  'midiFullSupport doit écrire le compositeur comme texte RP-026 standard',
);
assert.ok(
  !midiFull.includes('@TK:') && !midiFull.includes('@ST:') && !midiFull.includes('@SY:'),
  'midiFullSupport ne doit pas écrire de préfixe privé',
);

// 29. lyScores : liste JSON des \score et option lyScore sur convert.
const lySource = `\\version "2.24.0"
\\score { \\new Staff { \\fixed c' { c4 d e f } } \\layout { } }
\\score { \\new Staff { \\fixed c' { g4 a b c' } } \\midi { } }
`;
const lyList = wasm.lyScores(encoder.encode(lySource), { from: 'ly' });
assert.equal(lyList.scores.length, 2, 'lyScores doit lister les deux scores');
assert.equal(lyList.recommended, 0, 'la gravure est recommandée');
assert.equal(lyList.scores[1].midiOnly, true, 'le second score est MIDI seul');
assert.equal(lyList.scores[1].book, null, 'aucun \\book ici');
const lyBytes = encoder.encode(lySource);
assert.ok(
  text(wasm.convert(lyBytes, { from: 'ly', lyScore: 1 })).includes('<step>G</step>'),
  'lyScore sélectionne le second score',
);
assert.ok(
  text(wasm.convert(lyBytes, { from: 'ly' })).includes('<step>C</step>'),
  'sans lyScore, la recommandation est lue',
);

console.log(
  `node-smoke: ok (${pkgDir}, format détecté ${wasm.detect(mscx)}, ` +
    `taille ${new Uint8Array(readFileSync(join(esmDir, 'scoretk_wasm_bg.wasm'))).length} octets, ` +
    `scoretk ${wasm.version()})`,
);
