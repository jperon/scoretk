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
`tmp/ref-capxml/` (campagnes précédentes) et `tmp/cl-mesure/` (XSD 2.0 et 5.4
de cette campagne) ; aucun fichier tiers n'est distribué. L'énoncé du format est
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
Les features `capella-import` / `capella-export` sont activées par la CLI et
par le paquet wasm, **pas** par défaut dans `scoretk`. Le contrat `formats()`
de cantus est étendu sans compatibilité ascendante : il annonce douze formats,
dont `capx` en lecture et écriture.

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
- **Articulations** : les huit codes de `readCapxArticulation` sont convertis
  (`staccato`, `tenuto`, `staccato tenuto` → `Portato`, `staccatissimo`,
  `normalAccent` → `Accent`, `strongAccent` → `Marcato`, `weakBeat` →
  `SoftAccent`, `strongBeat` → `Stress`) et réécrits sous leur nom exact.
- **Tempo et métadonnées** : `<system tempo>` devient un `Tempo` du modèle
  (texte exact, première valeur en BPM) et est réécrit à l'export ; `<info>`
  est mappé de façon réversible : `author` → compositeur, `keywords` → titre,
  `comment` → parolier, `encodingSoftware` → version source (absent reste absent).
- **Altérations explicites** : `@display="force|suppress|parenth"` de `<alter>`
  devient `Note::accidental` (`user`, `visible`, `parentheses`) et revient
  exactement à l'export.
- **Agréments** : `SetCapGraceDuration` est reproduit — barres de trémolo →
  `Acciaccatura`, `postGrace` → `Grace*After`, durées 1/4, 1/16, 1/32 →
  `Grace4/16/32`, sinon `Appoggiatura` ; l'export réécrit les porteurs.
- **N-olets** : le dénominateur non réduit est conservé dans
  `Tuplet::normal_notes`, ce qui distingue `prolong` et `tripartite` sans
  ambiguïté, même quand le ratio réduit est 1/1. Les `<bracket>` sont écrits
  pour chaque groupe, y compris d'une seule durée.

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
compare les deux lectures. Sur les **27 fichiers** mesurés (18 fixtures GPL
4.7.4, `Nu_rue_mit_sorgen` et 8 petites fixtures CC0 ajoutées aux tests),
**27/27** conservent exactement notes, mesures, accords, silences, durées,
hauteurs, syllabes, articulations, agréments, altérations explicites, n-olets,
tempo et métadonnées (`pitches=exact`, `lyrics=exact`, `tuplets/tempo/
metadata exact`). `test1` à `test7` ont des profils différents (voir le
tableau du rapport) : aucune perte, seulement des effectifs distincts.
`testTuplet2` (166 notes, 14 n-olets), `articulations` (8 codes) et
`graces-advanced` (3 types d'agréments) sont compris.

La validation XSD a été faite avec `xmllint` (`nix-shell -p libxml2`) sur les
27 `score.xml` écrits : **27/27 valides** contre `CapXML-2.0.0.xsd`. Le XSD
publié contient trois erreurs de schéma (annotations mal placées, `xsd:bool`
au lieu de `xsd:boolean`, valeur par défaut vide incompatible avec un motif) ;
une copie *corrigée uniquement pour ces erreurs* a été utilisée, dans
`tmp/ref-capxml/`, sans modifier le téléchargement d'origine ni le dépôt.

## Mise en page et graphismes

Cette limite est **partiellement levée** : tout ce que le pivot porte déjà est
lu, et l'écrivain le restitue. Les preuves sont le schéma publié
(`CapXML-5.4.0.xsd`, lignes ci-dessous ; copie locale non versionnée dans
`tmp/cl-mesure/`) et le lecteur de référence 4.7.4 (`capxml.cpp`, `capella.cpp`).
Quand le C++ ignorait une donnée que le pivot sait stocker, scoretk la conserve :
cette divergence est explicite dans le tableau.

### Mise en page

| CapXML (schéma) | Pivot | Preuve et décision |
| --- | --- | --- |
| `<pages left/top/right/bottom>` (`xsd:1907-1913`, `Millimeter` `xsd:2981`), `paperSize`/`paperSizeX/Y` (`xsd:1914-1930`, `PaperNorm` `xsd:3173`), `landscape` (`xsd:1908`) | `StyleSettings.page_*_margin_in`, `page_width_in`, `page_height_in` | Le C++ ignore `<pages>` (`capxml.cpp:1275-1277`). scoretk convertit mm → pouces et écrit les deux `<pages>` quand le second porte `even="true"`. |
| `<layout/distances/staffLines small normal>` (`xsd:1571-1589`, `Millimeter`) | `style.spatium_mm`, `style.small_staff_mag = small/normal` | Lus par `capxLayoutDistances` (`capxml.cpp:1230-1242`) et appliqués par `convertCapella` (`capella.cpp:1189-1190`). |
| `<layout/distances/systems top between>` (`xsd:1592-1595`, `Gap` `xsd:2990`) | `style.frame_system_distance_sp` (`top`), `style.min_system_distance_sp` (`between`) | Le C++ utilise `topDist` comme hauteur de cadre (`capella.cpp:1346`) et force 8/12 sp (`capella.cpp:1191-1192`) : `between` est une amélioration, `top` une approximation du cadre par la distance cadre→système. |
| `<staffLayout/distances top/bottom>` (`xsd:2117-2129`, `Gap`) | `style.akkolade_distance_sp`, `style.staff_distance_sp` (maximum par layout) | Le C++ saute ces distances (`capxml.cpp:1174`). Le pivot n'a que deux valeurs globales : approximation documentée, réécrite à l'identique. |
| `<system>` successifs (`xsd:177-203`) | `Measure::line_break` sur la mesure qui termine chaque système ; `@pageBreak` (`xsd:253`) pose en plus `Measure::page_break` sur la dernière mesure du système | `convertCapella` pose un `LayoutBreak::LINE` après chaque système (`capella.cpp:1363-1383`) ; le pivot distingue désormais `LayoutBreak::PAGE` (`layoutbreak.h:66`) et l'écrit en retour sur le `<system>` concerné. |
| `@leftIndent` (`xsd:277`, `Gap`) du premier système | `style.first_system_indentation_sp` | Le C++ CapXML ne le lit pas (`capxml.cpp:1024-1027`, `explLeftIndent = 0`) et son application est commentée (`capella.cpp:1353-1357`). scoretk le conserve et le réécrit. |
| `@justified` (`xsd:244`), `@beamGrouping` (`xsd:205`), `@instrNotation` (`xsd:262`), `@rightIndent`, `pageBreakSingle`, `justifiedSingle`, `isCoda`, `<staff><extraDistance>`, `<pages first>`, `instrument/@panorama` | — | Aucun champ du pivot ; non conservés. |

### Graphismes (`<drawObj>`, schéma `xsd:1432-1454`)

| CapXML | Pivot | Preuve |
| --- | --- | --- |
| `<text>` sur une durée (`xsd:2944-2979`) | `StaffText` ; police, taille, italique et gras dans `RichText` | `SimpleTextObj::readCapx` (`capxml.cpp:595-624`), `processBasicDrawObj` (`capella.cpp:280-330`). `@x/@y/@align` et `@frame` n'ont pas de champ : perte L5 signalée. |
| `<text>` dans `<pageObjects>` (schéma `DrawObjects` `xsd:1466-1472`) | `Credit` : `align=center` → titre, `right` → compositeur, `left` → parolier | `readCapx` lit `pageObjects` (`capxml.cpp:1370-1372`) ; les alignements 0/1/2 → LYRICIST/TITLE/COMPOSER (`capella.cpp:1293-1335`). |
| `<richText>` (`xsd:2761-2780`) | — | Le texte est dans un fichier RTF/HTML **externe** (`file`, `fileHtml`) absent du ZIP à une entrée : non récupérable. Le C++ l'ignore aussi (`capxml.cpp:764-765`). scoretk enregistre une perte L3 explicite au lieu d'un objet graphique générique. |
| `<wedge decrescendo>` (`xsd:2856-2871`) | `SpannerType::Hairpin(Crescendo/Diminuendo)` | `capxml.cpp:783-787`, `capella.cpp:1101-1130`. `span` géométrique réduit à `noteRange`. |
| `<volta firstNumber lastNumber>` (`xsd:2882-2899`) | `SpannerType::Volta` + `VoltaInfo` | `capxml.cpp:791-795`, `capella.cpp:1052-1076`. Les crochets `leftBent/rightBent/upBent`, `dotted` et `allNumbers` n'ont pas d'équivalent. |
| `<slur>` (`xsd:2730`) | `SpannerType::Slur` | Étendue par `noteRange` ; les huit points de Bézier x1…y4 sont jetés, comme dans `capella.cpp:1004-1050` (`SlurObj::readCapx` est vide, `capxml.cpp:650-656`). |
| `<trill tr>` | `SpannerType::Trill` | `capxml.cpp:687-703`, `capella.cpp:1077-1100`. |
| `<octaveClef octave="±1\|±2">` (`xsd:2902-2924`) | `SpannerType::Ottava(8va/8vb/15ma/15mb)` | Ligne d'octave : équivalent direct dans le pivot. Le C++ CapXML ne la reconnaît pas (`readCapxDrawObjectArray`, `capxml.cpp:729-818`) : amélioration délibérée. |
| `<bracket noteRange>` | `Tuplet` | Consommé par la reconstruction des n-olets (`capxml.cpp:718-727`, `:530-547`), jamais réécrit comme objet graphique. |

**Sans équivalent dans le pivot** (liste précise, signalés en `Score::report`
quand ils sont rencontrés) : `<line>`, `<rectangle>`, `<ellipse>`, `<polygon>`,
`<metafile>`, `<pixmap>`, `<svg>`, `<wavyLine>`, `<notelines>`, `<group>`
(graphiques purs), `<guitar>` (le pivot n'a pas de diagramme d'accord), les
coordonnées et points de Bézier des objets, `BasicDrawObj/@placement`,
`@placementHint`, `@continued`, `@drawNormal`, `@behindNotes`, `@visibilityFlags`,
`@horizAlign/@vertAlign/@minDistY`, les couleurs par objet et les attributs de
forme des voltas/slurs. `<transposable>` a bien un équivalent (`Harmony`,
`capella.cpp:336-358`) mais n'est pas encore porté : il est signalé comme objet
non lu, pas comme absence de modèle.

### Jalon 3 — mesure avant/après

`cargo run -p scoretk-capella-import --example counts -- <fixtures.capx>` sur
les 18 fixtures 4.7.4 et `Nu_rue_mit_sorgen.capx` ; la colonne `breaks` compte
les `Measure::line_break` (et `Measure::page_break` pour `@pageBreak`), `credits` les textes de page, `wedges` les soufflets.

| | Avant | Après |
| --- | --- | --- |
| Sauts de système | 0 sur 19 | `test1/2/3/5/6` : 1 ; `testEmptyStaff1` : 2 ; `testEmptyStaff2` : 1 ; `testTuplet2` : 12 (14 systèmes, une mesure non alignée) ; `Nu_rue_mit_sorgen` : 3 (4 systèmes) |
| Taille de portée | 1,75 mm sur 19 | `testBarline` 1,88 ; `testTuplet2/3` 1,80 ; `Nu_rue` 1,52 mm |
| Format de page | 210,06 × 296,93 (défaut) sur 19 | `testBarline`, `testTuplet2/3` : 210 × 297 ; `Nu_rue` : 297 × 210 (paysage) |
| Textes de page / crédits | 0 | 3 dans la fixture `layout.score.xml` |
| Soufflets | 0 | 1 (`decrescendo`) dans `layout.score.xml` |
| Textes de portée | 3 (`testText1`), 3 (`testVolta1`), 17 (`Nu_rue`) | identique ; +1 dans `layout.score.xml` |
| Pertes L5 | `testText1` 3, `testVolta1` 3, `Nu_rue` 29 | 6, 6, 30 (alignements « center » désormais signalés) |

L'aller-retour est mesuré par `cargo run -p scoretk-capella-export --example
roundtrip` et couvert par les tests `roundtrip_keeps_page_layout_system_breaks_texts_and_hairpins`.
Les 19 `score.xml` réécrits valident contre `CapXML-2.0.0.xsd` (trois erreurs
du schéma publié corrigées dans la copie locale, comme au jalon 2), y compris
celui de la fixture `layout.score.xml` qui porte `<pageObjects>`, `<line>` et
`<richText>`.

## Pertes connues et décisions

- **Mise en page résiduelle** : coordonnées des textes et des objets, points de
  Bézier des slurs, géométrie exacte des systèmes, largeurs de portées, formes
  de voltas et les attributs listés ci-dessus. Format de page, marges, spatium,
  distances, tailles relatives et sauts sont désormais conservés dans le pivot
  et réécrits à l'export.
- **Plus de perte musicale connue** pour les articulations, le tempo, les
  n-olets (`prolong` inclus), les agréments, `explAlteration` et `<info>` :
  chacun a un test d'import et un test d'aller-retour exact, et les 27 fichiers
  mesurés le confirment. Là où MuseScore 4.7.4 ignorait une information,
  scoretk la conserve : il ne s'agit plus d'une limitation.
- **Détails encore hors périmètre, documentés** : tables de percussion 128
  entrées, objet `<guitar>`, graphiques (`<line>`, `<rectangle>`,
  `<polygon>`, …) et coordonnées/Béziers de la mise en page. Ces objets sont
  signalés dans `Score::report` quand ils sont rencontrés.
- **`.cap` binaire** : non pris en charge (aucun test, aucun code de repli).
- Le lecteur et l'écrivain n'utilisent aucun fichier disque, aucun thread et
  aucune horloge : les deux crates restent compilables pour
  `wasm32-unknown-unknown`.
