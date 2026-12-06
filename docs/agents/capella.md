# CapXML (`.capx`) — lecture, écriture et limites

## Périmètre

Les trois crates `scoretk-capella-{common,import,export}` couvrent le
**CapXML** (archive ZIP contenant la seule entrée `score.xml`) en versions 1.0,
2.0 et 5.4 ; l'ancien format binaire `.cap` est **hors périmètre**. Le lecteur
suit `importCapXml` / `convertCapella` de MuseScore Studio **4.7.4**
(`src/importexport/capella/internal/{capxml.cpp,capella.cpp,capella.h}`, tag
`v4.7.4`, commit `7688c005`), et le schéma publié par capella-software AG :

- <https://www.capella-software.com/CapXML/CapXML-5.4.0.html> et
  `CapXML-5.4.0.xsd` (Copyright © 2004-2025 Hartmut Ring, Bernd Jungmann,
  Christian Schauss ; Copyright © 2025 capella-software AG) ;
- `CapXML-2.0.0.xsd`, même source, pour l'espace de noms écrit en sortie.

Ces documents de référence sont des copies locales, non versionnées, dans
`tmp/ref-capxml/` ; aucun fichier tiers n'est distribué. L'énoncé du format est
le schéma ; les noms d'éléments/attributes cités dans le code sont ceux du
schéma et du C++ (`format-ref/capella.md`, `format-mapping/capella.md`).

## Architecture et branchement

| Crate | Rôle |
| --- | --- |
| `scoretk-capella-common` | `Error`, conversion des hauteurs (`pitch` est MIDI avec C5 = do central), durées, clefs, métriques, glyphes `capella3` |
| `scoretk-capella-import` | ZIP → arbre XML (décodage ISO-8859-1 ou UTF-8 selon la déclaration) → modèle intermédiaire privé → modèle pivot |
| `scoretk-capella-export` | modèle pivot → `score.xml` → ZIP à une entrée |

La façade expose `Format::Capx` (`"capx"`, extension `.capx`), détecté par
l'entrée `score.xml` d'un ZIP ou par l'espace de noms `capella.de/CapXML`.
Les features `capella-import` / `capella-export` sont activées par la CLI,
**pas** par défaut dans `scoretk` et pas dans le paquet wasm : le contrat
stable `formats()` de cantus reste inchangé (neuf formats annoncés).

```sh
scoretk partition.capx -o partition.musicxml
scoretk --from capx partition-sans-extension -o sortie.ly
scoretk partition.musicxml -o copie.capx
```

## Correspondances

- **Structure** : `<layout><staves><staffLayout>` → parties/portées (regroupées
  par `<bracket>`), `<systems><system>` concaténés dans le temps ; les noms,
  le programme MIDI et le volume sont conservés.
- **Rythme** : `<duration base dots>` → figure + points ; `<tuplet count>` est
  reconstruit en n-olet par comptage des notes, avec le `<bracket noteRange>`
  de la première ; les barres sont des objets du flux et délimitent des mesures
  dont la longueur réelle peut différer de la nominale.
- **Hauteurs** : `<head pitch="C5">` → MIDI 60 (`pitchStr2Char`,
  `capxml.cpp:437`) ; `<alter step>` donne l'altération ; `shape="none"` devient
  une tête en croix. Le modèle transposeur de MuseScore est appliqué dans la
  mesure du possible.
- **Paroles** : `<verse i hyphen>` → `Lyrics` (0-based, `Begin` si `hyphen`) ;
  `verseNumber` devient l'étiquette de couplet. Les trois couplets de
  `Nu_rue_mit_sorgen.capx` sont conservés.
- **Liaisons et textures** : `<tie begin>` → liaison de prolongation ;
  `<slur>`, `<wedge>`, `<volta>`, `<trill>` → `Spanner` dont l'étendue vient de
  `noteRange` ; les `<text>` en police `capella3` deviennent des nuances, des
  points d'orgue ou des arpèges (pas des textes).
- **Nuances et textes** : les autres polices deviennent des `StaffText`.
  L'export réécrit les nuances sous forme de glyphes `capella3` et les textes
  en police ordinaire.

## Mesures

### Jalon 1 — import

`Nu_rue_mit_sorgen.capx` (music21 corpus, fichier de test lu seul, non
redistribué) : 229 notes, 229 accords, 16 silences, **26 mesures**, **594
syllabes**, 3 portées en une partie, 6 n-olets. Les comptes de têtes (229) et
de `<verse>` (594) sont ceux que `music21/capella/fromCapellaXML.py` lit dans
le même fichier ; les signatures des 18 fichiers de test 4.7.4 (`test1` à
`test8`, `testBarline`, `testSlurTie`, `testTuplet1/2/3`, `testVolta1`,
`testText1`, `testPianoG4G5`, `testScaleC4C5`, `testEmptyStaff1/2`) sont
également reproduites (notes 21/21 pour `test1`, 9 notes + 1 silence pour
`testTuplet1`, 6 syllabes pour `testText1`, …). Le binaire `mscore` 4.7.4
présent sur la machine ne démarre pas ici (mélange de bibliothèques glibc,
`GLIBC_2.43` requis par `libasound`), donc l'oracle MuseScore est constitué
des `*.capx-ref.mscx` versionnés dans l'arbre 4.7.4, pas d'une réexportation.

```sh
nix develop -c cargo run -p scoretk-capella-import --example counts -- \
  tmp/corpus-capella/Nu_rue_mit_sorgen.capx
```

### Jalon 2 — aller-retour

`nix develop -c cargo run -p scoretk-capella-export --example roundtrip -- <entrée> <sortie>`
compare les deux lectures. Sur les 19 fichiers ci-dessus, **19/19** conservent
exactement notes, mesures, accords, silences, durées, hauteurs et syllabes
(`pitches=exact`, `lyrics=exact`) ; `testTuplet1` (9 notes, 2 mesures),
`testTuplet2` (166 notes, 14 mesures), `testVolta1` (slur/volta) et
`Nu_rue_mit_sorgen` (26 mesures, 594 syllabes) sont compris.

La validation XSD a été faite avec `xmllint` (`nix-shell -p libxml2`) sur les
19 `score.xml` écrits : **19/19 valides** contre `CapXML-2.0.0.xsd`. Le XSD
publié contient trois erreurs de schéma (annotations mal placées, `xsd:bool`
au lieu de `xsd:boolean`, valeur par défaut vide incompatible avec un motif) ;
une copie *corrigée uniquement pour ces erreurs* a été utilisée, dans
`tmp/ref-capxml/`, sans modifier le téléchargement d'origine ni le dépôt.

## Pertes connues et décisions

- **Mise en page** : coordonnées des textes et des objets, points de Bézier des
  slurs, géométrie des systèmes, largeurs de portées. Rapportées en L5 à la
  lecture ; l'export écrit des positions neutres conformes au schéma.
- **Articulations** : les huit codes de `readCapxArticulation` sont lus mais
  **aucun n'est converti** par MuseScore 4.7.4 (`capella.cpp:823-830`) ; la
  perte est enregistrée, par fidélité à la référence.
- **Tempo `<system tempo>`** : lu puis ignoré par 4.7.4 ; perte L4 enregistrée.
- **N-olets** : `tripartite` est retrouvé lorsque le dénominateur réduit est
  divisible par 3 ; `prolong` ne peut pas être distingué d'un simple `count`
  plus grand après réduction du ratio — l'export écrit toujours `prolong=false`.
- **Agréments** : le type (acciaccatura/appoggiature) est inféré de la
  présence de barres de trémolo dans la référence ; le modèle garde
  `Appoggiatura` et la perte est signalée.
- **Détails non modélisés** : `explAlteration` (forcer/supprimer une
  altération), tables de percussion 128 entrées, objet `<guitar>`,
  graphiques (`<line>`, `<rectangle>`, `<polygon>`, …), métadonnées
  `info`. Ces objets sont signalés dans `Score::report`.
- **`.cap` binaire** : non pris en charge (aucun test, aucun code de repli).
- Le lecteur et l'écrivain n'utilisent aucun fichier disque, aucun thread et
  aucune horloge : les deux crates restent compilables pour
  `wasm32-unknown-unknown`.
