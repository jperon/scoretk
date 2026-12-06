# Bilan aller-retour MEI avant passage au format pivot (2026-12-05)

Décision appliquée le 2026-12-05 : MEI est le format pivot (Cantus → Verovio,
échanges) et l'export complet est le seul comportement, même quand il s'écarte
de MuseScore 4.7.4. Ce document mesure ce que l'aller-retour MEI perd
**dans le modèle** ; la section 7 consigne les correctifs faits avant le
basculement et son résultat mesuré.

Aucun code source n'a été modifié pour ce bilan. L'outil de comparaison a été
écrit dans `tmp/mei-bilan-outil/` (crate Rust jetable dépendant de la façade) et
supprimé avant la remise. Les fichiers intermédiaires (MEI/ MusicXML exportés,
inventaires détaillés) étaient dans `tmp/mei-bilan-resultats/`, également supprimés.

## 1. Méthode

Pour chaque fichier source `S` :

1. `S → modèle` (lecture par la façade `scoretk`, `Options::default()` côté lecture) ;
2. `modèle → MEI` avec `Options::default()` puis `read(Format::Mei)` ;
3. `modèle → MEI` avec `mei_full_support: true` puis `read(Format::Mei)` ;
4. témoin : `modèle → MusicXML` (`Options::default()`) puis `read(Format::MusicXml)`.

Les quatre modèles sont comparés par inventaire d'objets
(`scoretk::model::inventory::inventory`, clé
`(layer, tick, staff, kind, value)`, comparée comme multiset). Cet inventaire
est celui de `layer_coverage.rs` : il ne mesure **que ce que le pivot modèle
contient**. Les faits de mise en page pure (groupes de portées, noms de parties,
numéros de couplet) n'ont pas de ligne d'inventaire : ils ne peuvent pas être
quantifiés ici et sont traités séparément (§4).

L'outil compte séparément les **objets manquants** (dans la source, absents du
modèle relu) et les **objets en excès** (créés par l'aller-retour). Le pourcentage
affiché est `matched / reference`.

### Corpus (20 fichiers, Morandi inclus)

Morandi : `/home/jacques/Musique/Partitions/Chorales/Noel/Morandi/R-P-Morandi-Courons-à-la-fête.ly`
(lecture seule, `\repeat segno`, `\volta`, `\fine`, trois couplets + refrain, quatre voix).

Autres fichiers, choisis dans `tests/corpus/` pour couvrir reprises, n-olets,
harmonies, nuances, agréments, groupes de portées, textes, tempo, neumes :

| Lot | Fichiers |
| --- | --- |
| LilyPond | `ly/v3_repeat39`, `ly/v3_testTuplets8`, `ly/v3_layout_elements`, `ly/v3_testChordSymbols`, `ly/v4_dynamics`, `ly/v3_grace`, `ly/v3_lyricsline01`, `ly/v3_testMultiInstrumentPart3`, `ly/v4_hairpins_and_repeats`, `ly/v4_testNoteheads2`, `ly/v4_timesig-09` |
| MuseScore | `v4/linked-ties.mscx` |
| MusicXML | `v3/testHarmony6.ref.musicxml`, `v4/hairpin_dynamic_inside.ref.musicxml`, `v4/testTempoPrecision.ref.musicxml` |
| ABC | `abc/v3_testChordSymbols.abc`, `abc/v3_lyricsline01.abc` |
| GABC | `gabc/gregorio_FactusEst.gabc`, `gabc/gregorio_pitches3.gabc` |

### Résultats agrégés (2 024 objets)

| Chemin | Objets retrouvés | Taux | Objets en excès |
| --- | ---: | ---: | ---: |
| MEI, export par défaut | 1 910 / 2 024 | **94,37 %** | 391, dont 282 paroles, 32 `style` |
| MEI, `--mei-full-support` | 1 976 / 2 024 | **97,63 %** | 369, dont 282 paroles, 32 `style` |
| MusicXML, par défaut (témoin) | 1 930 / 2 024 | **95,36 %** | 688, dont 419 `stem`, 64 `beam` |

Le passage au mode complet gagne 66 objets sur 2 024, mais **n'élimine pas les
excès de paroles** et **régresse sur un fichier GABC**. Le mode complet n'est
donc pas encore un aller-retour lossless sur ce corpus varié (48 objets
manquants restants).

Catégories demandées : **(a)** MEI 5.1 ne sait pas l'exprimer (citation RNG /
Guidelines) ; **(b)** l'export ne l'écrit pas ; **(c)** la relecture ne le lit
pas ou le lit mal ; **(d)** les deux.

## 2. Tableau des pertes

Légende des chemins : `✓` objet conservé, `✗` perte, `✗+` perte *et* objet
inventé, `—` fait absent du modèle source (non mesurable par inventaire).
Les nombres sont des objets d'inventaire.

| Élément | Exemple (fichier, objet) | MEI standard | MEI complet | MusicXML | Cat. | Lieu dans le code |
| --- | --- | ---: | ---: | ---: | :--: | --- |
| **Paroles dupliquées / superposées** | Morandi : 178 `<syl>` écrits, 444 relus → **266 en excès** sur la portée haute ; `ly_layout` 5, `xml_harmony` 9 | ✗+ 266 | ✗+ 266 | ✓ | **(c)** | `mei-import/src/reader.rs:771`, `:838` appellent `read_verses(track)` ; `mei-import/src/controls.rs:198-201` le rappelle avec `Track::from_raw(0)` via `read_control_event("verse")`. L'écriture est correcte (178 `<syl>` pour 178 objets). |
| **Double barre `\bar "||"`** | Morandi ticks 6, 12, 18 (`barline value=Double`) ; `ly_repeat39`, `ly_rptbar` | ✗ 3 | ✗ 3 | ✗ 3 | **(d)** | Écriture : `mei-common/src/convert.rs:895-899` ne dérive `@right` que de `measure.end_bar_line` ; `mei-export/src/writer.rs` n'écrit aucun `SegmentItem::BarLine`. Lecture : `mei-import/src/reader.rs:1048-1056` met `end_bar_line`, `mei-import/src/barlines.rs:38` ne recrée que des barres de fin de mesure. MEI 5.1 a `<barLine form="dbl">` (`data.BARRENDITION`). |
| **Trémolo à deux accords** (`\repeat tremolo 4`) | `ly/v4_timesig-09` : `tremolo Start/Stop` → `Single` (20 objets, 20 en excès) | ✗ 20 | ✗ 20 | ✗ 17 | **(b)+(c)** | `lilypond-import/src/events.rs:2155-2167` pose `TremoloKind::Start/Stop` sans `tremolo_two_chord` ; `mei-export/src/writer.rs:1015-1031` choisit `<bTrem>` ; `mei-import/src/reader.rs:1118-1143` ne sait reconstruire `Start/Stop` que depuis `<fTrem>`/`<dir>`. |
| **Transposition changeante d'instrument** | `ly/v3_testMultiInstrumentPart3` : 16 notes de concert (60, 67…) → notes écrites (56, 63…) | ✗ 16 | ✓ | ✗ 8 | **(b)** | `mei-export/src/writer.rs:919-929` : `effective_transpose()` seulement si `full_support` ; porteur `<scoreDef><staffGrp><staffDef @trans.diat/@trans.semi>` (§12 de `mei.md`). |
| **Vitesse des nuances (`dynamic.velocity`)** | Morandi 3, `ly_dynamics` 3, `ly_rptbar` 4, `xml_hairpin` 3 | ✗ 14 | ✓ | ✓ | **(b)** | `mei-export/src/writer.rs:1365-1380` : `<dynam @val>` uniquement en mode complet. En standard, `dynamToMEI` n'écrit que le texte. |
| **Segno / Fine / D.S. al Fine** | Morandi : 4 `marker`, 2 `jump` sur la portée 2 | ✗ 6 | ✓ | ✗ 9 | **(b)+(c)** | `mei-export/src/writer.rs:665-682` : `@staff` sur `<repeatMark>` seulement en mode complet ; `mei-import/src/controls.rs:903-935` retombe sur `Track::from_raw(0)` sans `@staff`. Le texte du `<repeatMark>` ne porte pas le label MuseScore (`segno`, `fine`). |
| **Instruments / MIDI (program, channel, volume, pan)** | Morandi `program` 2, `instrument` 1 ; `xml_hairpin`/`xml_tempo` `channel/pan/volume` 1 chacun ; `xml_harmony` `title`/`credit` | ✗ 8 | ✓ (sauf 1) | ✓ | **(b)** | `mei-export/src/header.rs:266-268`, `:401-427` (`<instrDef @midi.*>`) et `writer.rs` (`<dir>` d'instrument) : porteurs additionnels. |
| **Agréments, grâces, arpèges, liaisons de grâces** | `v4/linked-ties.mscx` : `tie` 2, `grace` 2, `grace-note` 2 ; `ly_layout` : `arpeggio` 2, `grace` 2 | ✗ 8 | ✓ | ✓ | **(b)** | `mei-export/src/writer.rs::write_graces` et les `<arpeg>`/`<artic>`/`<tie @startid/@endid>` en mode complet (§10.2/§12.2 de `mei.md`). |
| **Sous-titre** | `ly/v3_layout_elements` : `title value=subtitle:Just an artificial score…` | ✗ 1 | ✗ 1 | ✗ 1 | **(c)** | `mei-export/src/header.rs:37-42` écrit bien `<title type="subordinate">`, mais `mei-import/src/header.rs:60-70` ne remet `first = false` que si le texte est non vide : le `<title/>` vide est `continue`, donc le sous-titre est lu comme `work_title`. |
| **Base de n-olet** | `ly/v3_testTuplets8` : `tuplet value=3/2:1/16:1/2` → `…:1/8` (4 objets) | ✗ 4 | ✗ 4 | ✗ 4 | **(c)** | `mei-import/src/reader.rs::read_tuplet` déduit `base_len` du premier événement portant `@dur` ; les `<tuplet num=3 numbase=2>` imbriqués de `ly_tuplets.full.mei` redonnent `1/8`. MEI 5.1 porte bien `@num`/`@numbase` (§4.3.4 de `format-ref/mei.md`). |
| **Signes grégoriens (GABC avec NABC)** | `gregorio_FactusEst.gabc` : `e:!`, `f:!`, `g:/`, `g:___//`, `g:v./`, `h:!` | ✓ | ✗ 6 | ✓ | **(b)** | Régressions **uniquement** quand le mode complet est activé : `scoretk/src/hooks.rs:400` fixe `gabc_private: !options.mei_full_support`. Mesure de contrôle dans `tmp` : `full_support=true` + `gabc_private=true` → **460/460**. Les porteurs `<signifLet type="gabc-*">` disparaissent sinon. |
| **Numéro d'œuvre (`work_number`)** | `ly_layout`, `ly_tuplets`, `xml_harmony` | ✗ 3 | ✓ | ✓ | **(b)** | `mei-export/src/header.rs:47-50` : `<title type="work-number">` en mode complet seulement. |
| **Crédits et positions de crédits** | Morandi : `credit` 2, `credit-position` 2 ; `xml_harmony` 1 | ✗ 5 | ✓ | ✓ | **(b)** | `writePgHead` (`mei-export/src/header.rs:155-195`) : `<rend @n/@halign/@valign/@fontsize>` en mode complet. |
| **Identité exacte d'instrument** | ABC : `instrument value=0:voice.vocals` → `0:voice` | ✗ 2 | ✗ 2 | ✗ 2 | **(a)** → **(b)+(c)** | `mei-export/src/header.rs` écrivait `<label>`/`<labelAbbr>` + `@midi.instrnum` ; le lecteur reconstruisait l'id par `recognize_musicxml_id`. **Corrigé en §8** par le porteur standard `<instrDef @label>` : ce n'était pas une limite du format, mais l'absence de porteur dans l'écrivain et la priorité donnée au nom lisible à la relecture. |
| **Transposition de lecture (L5, `playback-transposition`)** | Morandi : `PlaybackTransposition { chromatic: 0 }` | ✗ 1 | ✗ 1 | ✗ 1 | **(a)** | MEI 5.1 `att.transposition` ne porte que `@trans.diat`/`@trans.semi` (écrite → sonante) : RNG local `mei-all-5.1.rng:23262-23274` (`$SCORETK_SPECS_DIR/mei/`), `format-ref/mei.md:106`. Aucun attribut de transposition « lecture seule ». Ici la valeur est 0 (identité), impact musical nul. |
| **Signatures dupliquées par voix** | Morandi : `key-sig`/`time-sig` 2 chacun (deux voix sur la même portée) | ✗ 4 | ✗ 4 | ✗ 4 | source | Le lecteur LilyPond crée une signature par voix ; MEI n'en écrit qu'une par portée. Ce n'est pas une perte musicale (le modèle source sur-représente le fait). |
| **`style` : marges paire/impaire inventées** | 8 objets `page_even_*`/`page_odd_*` par fichier en mode complet | — | ✗+ 8/fichier | ✗+ 8/fichier | **(b)** | `mei-export/src/header.rs:234-238` écrit `page.*` ; `mei-import/src/header.rs` les déplie en `page_even_*` et `page_odd_*`, absents du modèle source. Faux faits, pas des pertes. |

### Ce que le mode complet change *en plus* des objets du tableau

- **Attributs d'écriture** : `accid.ges` devient `accid` (`mei-export/src/writer.rs:1222-1244`),
  `@tstamp` passe à 9 décimales. La conformité normalisée aux 56 références
  MuseScore tombe de **97,44 % (3 913/4 016) à 77,17 % (3 099/4 016)** —
  mesure refaite avec la méthode exacte de `mei_conformity.rs` sur un outil jetable.
  La cause dominante est le passage de `@accid.ges` à `@accid` (par exemple
  `note{accid.ges=s,dur=8,oct=4,pname=c}` : 95 occurrences manquantes).
- **Nouveaux porteurs** : `<barLine form="dashed">`, `<dir type="mscore-…">`,
  `<dynam val>`, `<instrDef @midi.*>`, `<title type="work-number">`,
  `<rend @n>`, `<multiRest>`, `<harm><fb><f>`, `<trill>`/`<turn>`/`<mordent>`
  natifs. MEI complet est valide 56/56 contre `mei-all-5.1.rng` (`mei.md` §12.3),
  le défaut reste invalide contre `mei-basic-5.1.rng` (bagage 4.7.4 hérité).

## 3. Faits déjà mesurés sur Morandi (gravure), revus au modèle

| Fait observé en gravure | Résultat de cette mesure |
| --- | --- |
| `segno`, `D.S. al Fine` perdus | Confirmé en **standard** (4 `marker` + 2 `jump`) ; **récupérés en complet** grâce à `@staff` sur `<repeatMark>`. Le texte du repère ne contient pas le label MuseScore, mais l'identité musicale est restaurée. |
| Doubles barres perdues | Confirmé dans **les deux** modes (3 objets `barline Double`) : catégorie (d), correctif indépendant du passage au défaut. |
| Accolade `ChoirStaff`, noms « Staff 1 » | Absents du modèle pivot (aucune ligne d'inventaire) : non mesurables ici. MEI 5.1 a `<staffGrp @label>` / `<staffDef @label>`, mais `Score`/`inventory` ne portent pas ces noms de groupes. Correctif = modèle + écrivain, pas seulement MEI. |
| Numéros de couplet (`\set stanza`) | Absents du modèle pivot. MEI a `<verse @n>`, mais le modèle ne conserve que l'index de couplet (`0:`, `2:`), pas le libellé « 1. », « R. ». |
| Deux couplets superposés sur la portée du haut | Confirmé et localisé : 178 `<syl>` écrits → 444 relus (266 en excès), cause `controls.rs:198-201`. **Non corrigé par le mode complet.** |

**Mise à jour (2026-12-05)** : les deux faits de la ligne « Accolade
`ChoirStaff`, noms « Staff 1 » » et de la ligne « Numéros de couplet » ont
maintenant un porteur : `Lyrics::stanza` et `<verse><label>` d'un côté,
`Part::group_name`/`group_abbr` et `<staffGrp>`/`<staffDef>` `<label>` de
l'autre (§4 de `mei.md` et §4 de `lilypond.md`). Les tests réduits sont dans
`crates/scoretk/tests/mei_residus.rs` et
`crates/scoretk-lilypond-export/tests/corpus_lilypond.rs`.

## 4. Liste priorisée de correctifs

Effort en jours-homme approximatifs, hors revue/CI.

| Priorité | Correctif | Impact mesuré | Effort |
| :--: | --- | --- | ---: |
| **P1** | Supprimer la double lecture des `<verse>` : dans `controls.rs::read_control_event`, ne pas rappeler `read_verses` pour un enfant déjà traité par `reader.rs::read_note`/`read_chord` (ou transmettre la piste réelle). Ajouter un test Morandi/`xml_harmony` sur le compte de `lyric`. | 282 objets en excès, dont la superposition de couplets de Morandi ; affecte **les deux** modes MEI, pas le témoin MusicXML | 0,5–1 j |
| **P2** | Découpler `gabc_private` de `mei_full_support` dans `scoretk/src/hooks.rs:400` **avant** d'inverser le défaut ; vérifier que les neuf exemples Gregorio restent à 100 % en mode complet. | 6 notes sur `gregorio_FactusEst.gabc`, régression introduite par le basculement | 0,5 j |
| **P3** | Écrire les barres de segment : `<barLine form="dbl">` pour `SegmentItem::BarLine`, et les relire comme segments (pas seulement `measure.end_bar_line`). Couvrir Morandi, `v3_barlinedelete`, `ly_repeat39`. | 5 doubles barres sur 3 fichiers, catégorie (d) | 1–2 j |
| **P4** | Trémolo à deux accords : faire écrire `<dir type="mscore-tremolo-two-chord-…">` dès que `TremoloKind != Single` (indépendamment du drapeau `tremolo_two_chord`), et poser ce drapeau dans le lecteur LilyPond `events.rs:2155`. | 20 objets sur `ly/v4_timesig-09` (+17 dans le témoin MusicXML) | 1 j |
| **P5** | Corriger `mei-import/src/header.rs:60-70` : mettre `first = false` même pour un `<title/>` vide. | 1 sous-titre (`ly_layout`) | 0,25 j |
| **P6** | Ancrer les `<repeatMark>` par `@staff` dans le mode standard, ou inférer la piste dans le lecteur quand `@staff` manque. Devenir automatique si le mode complet passe au défaut. | 4 `marker` + 2 `jump` (Morandi) | 0,5–1 j |
| **P7** | Reconstitution de la base de n-olet dans `read_tuplet` (descendre au premier événement porteur de `@dur`, cas des `<tuplet>` imbriqués avec `<beam>`), comme pour MusicXML. | 4 objets sur `ly/v3_testTuplets8` | 1–2 j |
| **P8** | Avant le basculement, adapter les oracles : `mei_conformity` doit accepter `accid` comme `accid.ges` (sinon 97,44 % → 77,17 %) ; `valide-corpus.py` doit cesser d'exiger l'octet-pour-octet avec `master` pour le défaut. | 3 099 événements normalisés ; oracle de validation | 1–2 j |
| **P9** | Ajouter au modèle des emplacements pour noms de groupes/portées (`ChoirStaff`, « Staff 1 ») et libellés de couplets, puis les écrire avec `<staffGrp @label>` / `<verse @label>`. | Faits visibles en gravure mais absents de l'inventaire | 3–5 j |

Les correctifs P3, P4, P6 et les porteurs d'instruments/nuances/crédits sont
déjà implémentés dans le **mode complet** (`docs/agents/mei.md` §10–§14). Le
basculement au défaut les rend effectifs sans nouveau code ; P1, P2, P5 et P7
restent nécessaires dans tous les cas.

## 5. Ce que changerait le passage de `--mei-full-support` au défaut

### Tests et oracles à revoir

| Fichier | Constance actuelle | Effet du basculement |
| --- | --- | --- |
| `crates/scoretk/tests/mei_conformity.rs::mei_export_matches_musescore_474_references` | `write(..., &Options::default())` comparé de façon normalisée aux 56 `*.ref.mei` ; **97,44 %**, seuil 90 % | Échoue à **77,17 %** avec le mode complet (`accid` au lieu de `accid.ges`). |
| `crates/scoretk/tests/layer_coverage.rs` | ligne « round trip défaut » et ligne `mei_full_support_residual` ; tableaux `mei_core_loss_diagnostic`, `mei_full_loss_table`, `mei_import_figure_without_absent_carriers` | Les deux lignes deviennent identiques ; les titres et les pourcentages historiques (96,26 % défaut / 100 % complet) doivent être réécrits. |
| `crates/scoretk/tests/mei_samples.rs` | compare défaut et `mei_full_support` sur 130 encodages officiels ; `mei_samples_private_carrier_inventory`, tests de porteurs privés | Même duplication de lignes ; le test « pas de jeton privé scoretk » reste valable, mais la ligne « défaut byte-identique à `master` » n'a plus de sens. |
| `crates/scoretk/tests/gabc_mei_neumes.rs::cmn_scores_still_use_the_unchanged_mei_basic_path` | exige `meiversion="5.1+basic"` et l'absence de `<syllable>` dans l'export par défaut | Échoue : le défaut devient `5.1` avec module NEUMES. |
| `crates/scoretk/tests/gabc_nabc.rs::default_mei_output_is_unchanged_without_full_support` | exige l'absence de `gabc-nabc` et l'égalité des octets avec `master` | Échoue (seconde portée manuscrite dans le défaut). |
| `crates/scoretk/tests/gabc_standard_carriers.rs::mei_full_support_writes_no_private_carrier` | vérifie le mode complet explicitement | Redondant, mais les attentes sur le défaut (porteurs privés `gabc-*`) changent : voir P2. |
| `scripts/oracle/mei/valide-corpus.py` / `valide-corpus.sh` | mode (a) « défaut, octet pour octet identique à `master`, `mei-basic` » ; mode (b) complet, `mei-all` | Le mode (a) doit être supprimé ou redéfini ; l'hypothèse d'identité d'octets avec MuseScore n'est plus tenable. |
| `scripts/gen-mei-references.sh` | régénère 56 `*.ref.mei` avec MuseScore 4.7.4 | Reste utile comme référence historique, mais cesse d'être la cible du défaut. |
| `crates/scoretk/tests/gabc_corpus.rs`, `gabc_cross_formats.rs` | comparent les sorties GABC en mode par défaut | Le gain P2 doit être vérifié sur ces corpus. |

### Autres usages

- `crates/scoretk/src/options.rs:123` : `Options::default().mei_full_support = false` → `true`.
- `crates/scoretk/src/convert.rs:73` : la façade `convert()` **force** `mei_full_support: false` ; il faut la mettre à `true` ou la faire suivre `Options::default()`, sinon le wasm et `convert()` restent en 4.7.4 alors que l'API `write()` aurait changé.
- `crates/scoretk-cli/src/main.rs:125` : `--mei-full-support` devient un no-op ; prévoir `--no-mei-full-support`/`--mei-parity` pour conserver un mode de comparaison avec MuseScore (utile à `mei_conformity` et au dépannage).
- `crates/scoretk-wasm/src/api.rs:391` et `crates/scoretk-wasm/src/options.rs:38` : l'option JS `meiFullSupport` conserve une valeur par défaut `undefined` ; le contrat wasm (`docs/agents/mei.md` invariant 5 de `AGENTS.md`) n'impose pas de valeur MEI, donc aucun changement de signature, seulement le comportement par défaut.
- `crates/scoretk/src/hooks.rs:400` : `gabc_private: !options.mei_full_support` doit être découplé impérativement (P2), sinon le chant grégorien perd six signes par défaut.
- Gravure Cantus → Verovio : le mode complet produit un MEI `5.1` valide (56/56) contre un défaut `5.1+basic` invalide (0/56, §12.3 de `mei.md`). C'est un argument favorable au basculement, à condition de corriger P1 et P2 : les paroles dupliquées et les signes grégoriens perdus seraient sinon visibles dans le SVG.

## 6. Conclusion

Le passage au mode complet récupère l'essentiel des faits que le mode 4.7.4
n'écrit pas (nuances, instruments, repères avec portée, transpositions,
crédits, grâces, numéros d'œuvre) : **+66 objets / 2 024 (+3,26 points)**. Il
ne corrige **aucune** des erreurs de relecture : paroles dupliquées (P1),
sous-titre (P5), base de n-olet (P7), doubles barres (P3), trémolos (P4). Il
introduit même une régression GABC par couplage d'options (P2) et une chute de
conformité de 20 points avec l'oracle MuseScore (P8).

Recommandation : faire P1, P2, P3, P5 et P8 **avant** d'inverser le défaut,
puis P4/P6/P7 si l'objectif est un aller-retour réellement lossless. Le
basculement lui-même ne nécessite que deux lignes (`options.rs`, `hooks.rs`) ;
ce sont les tests et les oracles qui portent le coût de la migration.

## 7. Issue (2026-12-05)

P1 (`1925e6cc`), P5 (`27561b86`) et P2 (`09d07139`) ont été faits avant le
basculement, puis l'option a été supprimée de la façade, de la CLI, du wasm et
des hooks : l'écrivain complet est le seul chemin. Le test de non-régression
`mei_lyrics.rs` échouait avant P1 (24 paroles au lieu de 8 sur deux couplets),
celui de `mei_facade.rs` avant P5 (sous-titre lu comme titre), et
`gabc_mei_facade.rs` avant P2 (porteur `gabc-nabc` supprimé) ; ils passent tous.

Morandi, même mesure qu'en §1 (`S → modèle → MEI → modèle`, inventaire
`(layer, tick, staff, kind, value)`) :

| | Objets retrouvés | Taux | Manquants | En excès | `lyric` |
| --- | ---: | ---: | ---: | ---: | ---: |
| Avant | 540 / 566 | 95,41 % | 26 | 286 (266 paroles, 8 `style`, 1 `clef`) | 178 → 444 |
| Après | 558 / 566 | **98,59 %** | 8 | 9 (8 `style`, 1 `clef`) | 178 → 178 |

Les pertes restantes sont les 3 doubles barres (P3), les 2 signatures
dupliquées par voix (source sur-représentée), la transposition de lecture et 8 objets
`style` inventés par la relecture. P3, P4 et P7 n'ont pas été traités :
hors du périmètre demandé. Les oracles ont été adaptés (P8) : conformité
normalisée 94,27 % avec `accid` accepté pour `accid.ges`, validation RelaxNG
d'un seul mode, et suppression des tests d'identité octet pour octet avec
`master`.

P3 a été fait le 2026-12-05 : les `SegmentItem::BarLine` deviennent des
`<barLine form="dbl|end|…">` dans le `<layer>`, écrits juste avant l'événement
du même tick ; la lecture les transforme en segment `BarLine` au tick courant,
sauf en fin de mesure où ils restent `end_bar_line` (une seule barre finale,
y compris dans une mesure incomplète). Porteur standard : `mei_barLine` +
`data.BARRENDITION` (`mei-all-5.1.rng:5910`, `:19983`, `:25601`) et position
métrique des événements (Guidelines §4.2.6 de `cmn.html`). Les tests
`mid_measure_bar_line_is_written_at_its_tick_and_read_back` et
`bar_line_elements_are_segments_except_at_the_end_of_the_measure` échouaient
avant le correctif ; `mei_round_trip_keeps_one_final_bar_line_in_a_short_measure`
est le garde-fou de la barre finale. La relecture de Morandi et
`barlinedelete.mei` valide contre `mei-all-5.1.rng`. Morandi, même mesure qu'en
§1 : **559/566 (98,76 %) → 561/566 (99,12 %)**, manquants 7 → 5 (les deux
doubles barres des ticks 6 et 12), excès 9 inchangé, `barline` 52 → 52 ; la
barre finale du tick 18 reste une barre de fin. Restent 2 `key-sig`, 2
`time-sig` et 1 `playback-transposition`.

**Point 1 (2026-12-05, signatures Morandi).** Aucune de ces cinq pertes n'est
une perte musicale, et l'écrivain MEI n'est pas à corriger. L'armure et la
mesure sont des propriétés de la **portée**, portées par `<scoreDef>`/
`<staffDef @keysig @meter.count @meter.unit @meter.sym>` (RNG local
`mei-all-5.1.rng:20980`, `:21671`, `:21681`, `:21691` ; `format-ref/mei.md` §4) :
le lecteur LilyPond crée une signature par voix, donc la source sur-représente
le fait (deux objets identiques au même tick/portée pour deux voix). La
transposition de lecture vaut `chromatic: 0` : `att.transposition` ne porte que
l'écart écrit → sonant (`mei-all-5.1.rng:23262-23274`), il n'existe pas de
porteur « lecture seule » et un écart nul ne change aucune hauteur. La mesure
est donc normalisée (déduplication des signatures par tick/portée/valeur,
rejet de la transposition identité), sans toucher à l'export. Test réduit
`morandi_signatures_are_one_fact_per_staff_after_normalization` (`mei_residus.rs`)
: 3 pertes avant normalisation, 0 après. Morandi **561/566 (99,12 %) brut →
561/561 (100 %) normalisé**, excès 9 inchangé ; corpus des 20 fichiers
**1 986/2 024 (98,12 %) → 1 986/2 019 (98,37 %)** (seuls les cinq faits
sur-représentés quittent le dénominateur).

**Point 2 (P4, trémolo à deux accords — corrigé le 2026-12-05).** La première
tentative (commit `3d76d58f`) enveloppait chaque accord dans un `<bTrem>` et
ajoutait un `<dir type="mscore-tremolo-two-chord-*">` privé : c'était faux,
`<bTrem>` décrivant un trémolo sur un accord unique. `mei_fTrem`
(`mei-all-5.1.rng:10429`) exige au contraire **deux** enfants `chord`/`note`.
L'écrivain ouvre donc un `<fTrem>` sur l'accord `Start` et le referme après le
`Stop` suivant ; `@unitdur` est déduit du nombre de barres du modèle
(`1 → 8`, `2 → 16`, `3 → 32`, …, `att.tremMeasured/@unitdur` :9719,
`data.DURATION.cmn` :7957), et non pas figé à `32`. Les deux enfants portent le
double de la figure écrite et leur `@dur.ges` réel
(`cmn.html` §"Fingered tremolo", `format-ref/mei.md` §9) ; la relecture
divisionne `@dur` par deux, conserve la durée gesturale et restaure `Start`/
`Stop` avec `tremolo_two_chord`. Le `<dir>` privé n'est **ni écrit ni lu** :
aucune compatibilité ascendante, conformément à la règle du projet. La
relecture d'un `<fTrem>` à un seul enfant a aussi été retirée : les deux
références MuseScore 4.7.4 du corpus qui portent un `<fTrem>`
(`v4/copypaste_parts`, `v4/timesig-09`) ont **11 `<fTrem>` à deux enfants et
0 à un seul**, et les 130 encodages officiels n'en contiennent aucun. Un
`<fTrem>` non conforme à la RNG est lu comme musique, sans inventer de genre.
Test réduit
`two_note_tremolo_keeps_its_start_and_stop_kinds` : avant, aucun `<fTrem>` ;
après, 0 `<bTrem>`, 0 porteur privé, un `<fTrem unitdur="32">` à deux `<note
dur="4">`, genres relus et inventaire complet. Test unitaire
`two_chord_tremolo_writes_a_complete_ftrem` ajouté. Sortie validée par `jing`
contre `mei-all-5.1.rng`. `ly/v4_timesig-09` : 10 `<fTrem>`, 0 `<bTrem>`, 0
porteur privé, 76/76 ; corpus des 20 fichiers inchangé par cette correction
**2 010/2 024 (99,31 %)**, excès 56 ; Morandi inchangé (561/566).

**Point 3 (P7, base/longueur de n-olet).** `read_tuplet` prenait
`len = base_len × numbase`, ce qui est la durée *écrite* d'un n-olet simple :
dans un n-olet imbriqué, la portée réelle est la somme des ticks parcourus par
ses événements, déjà divisés par le produit des ratios (`advance`). MEI 5.1 ne
porte que `@num`/`@numbase` (*Guidelines* §4.3.4, RNG `mei_tuplet`
`mei-all-5.1.rng:11105`) et `att.duration.musical/@dur` sur les événements, y
compris sous `<beam>` (`format-ref/mei.md` §9) : la longueur se déduit donc de
la lecture, pas d'un attribut. Le lecteur recalcule `len` après
`read_elements` (repli sur l'ancienne valeur si le n-olet est vide). Test réduit
`nested_tuplet_lengths_are_reconstructed_in_absolute_ticks` : 0/2 avant, 2/2
après ; le test unitaire `reads_nested_tuplets_with_stacked_ratios` attend
désormais `1/6` (et non `1/4`) pour le 5/4 imbriqué dans le 3/2, comme dans la
source `ly/v3_testTuplets8`. Sortie `jing`-valide. Corpus des 20 fichiers
**2 006/2 024 (99,11 %) → 2 010/2 024 (99,31 %)**, excès 60 → 56 ;
`ly/v3_testTuplets8` 82/87 (94,25 %) → 86/87 (98,85 %). Morandi inchangé
(561/566 brut, 561/561 normalisé). Bilan final : les cinq objets restants de
Morandi sont des faits sur-représentés ou une identité sans porteur MEI ; les
20 fichiers ne présentent plus de perte P4/P7, le résidu mesuré (14 objets)
étant les pertes `instrument`/`barline` déjà documentées hors de ce périmètre.
Ces 9 objets (7 `instrument`, 2 `barline`) ont depuis été corrigés : voir §8.

## 8. Les neuf derniers résidus (2026-12-06, branche `mei-residus`)

Méthode identique à §1, sur les mêmes 20 fichiers et le même inventaire
`(layer, tick, staff, kind, value)` : `S → modèle → MEI (défaut) → modèle`.
L'outil jetable `tmp/mr-measure/` (crate Rust hors workspace, dépendant de la
façade) imprime chaque objet manquant avec son fichier et son porte ; il est
supprimé avec les temporaires de la tâche. Mesure de départ reproduite :
**2 010/2 024 = 99,31 %**, soit exactement le chiffre de §7. Les cinq autres
objets manquants (2 `key-sig`, 2 `time-sig`, 1 `playback-transposition` de
Morandi) sont ceux de §7 point 1 : faits sur-représentés par la source ou
identité sans effet musical, exclus par normalisation, hors des neuf résidus.

| # | Fichier | Objet perdu (`kind:valeur`) | Cause prouvée | Porteur / correctif | Statut |
| :--: | --- | --- | --- | --- | --- |
| 1 | `ly/v3_testTuplets8.ly` | `instrument:0:voice.vocals` | `<instrDef midi.instrnum="52">` + `<label>Voice</label>` ; la relecture prend `recognize_musicxml_id("Voice", None)` = `voice` avant le programme MIDI | `<instrDef @label="voice.vocals">` ; le lecteur priorise `@label` | corrigé |
| 2 | `ly/v3_testChordSymbols.ly` | `instrument:0:voice.vocals` | `<label>Voice</label>` + programme 52 relus comme `voice` | `<instrDef @label="voice.vocals">` | corrigé |
| 3 | `ly/v3_lyricsline01.ly` | `instrument:0:voice.vocals` | `<label>Voice</label>` + programme 52 relus comme `voice` | `<instrDef @label="voice.vocals">` | corrigé |
| 4 | `v3/testHarmony6.ref.musicxml` | `instrument:0:voice.vocals` | `<label>Voice</label>` + programme 52 relus comme `voice` (les attributs `midi.channel/volume/pan` ne portent pas l'id) | `<instrDef @label="voice.vocals">` | corrigé |
| 5 | `abc/v3_testChordSymbols.abc` | `instrument:0:voice.vocals` | `<label>Voice</label>` + programme 52 relus comme `voice` | `<instrDef @label="voice.vocals">` | corrigé |
| 6 | `abc/v3_lyricsline01.abc` | `instrument:0:voice.vocals` | `<label>Voice</label>` + programme 52 relus comme `voice` | `<instrDef @label="voice.vocals">` | corrigé |
| 7 | `ly/v4_hairpins_and_repeats.ly` | `instrument:0:Klavier` | Le nom d'instrument LilyPond sert d'id ; la relecture le reconnaît comme `keyboard.piano` (programme 0) | `<instrDef @label="Klavier">` ; le lecteur priorise `@label` | corrigé |
| 8 | `ly/v3_repeat39.ly`, mesure 3 (tick 3, portée 0) | `barline:EndRepeat` | La source porte un segment `EndBarLine` de type `EndRepeat` ; l'écrivain ne collectionne que `SegmentType::BarLine` et se contente de `@right="rptend"`, tandis que `barlines::finalize` saute volontairement les fins de reprise : le segment n'est jamais recréé | `<barLine form="rptend"/>` explicite en fin de couche ; le lecteur insère le segment `EndBarLine` quand l'élément explicite est en fin de mesure | corrigé |
| 9 | `ly/v4_hairpins_and_repeats.ly`, mesure 2 (tick 2, portée 0) | `barline:EndRepeat` | Même cause qu'en 8 : `@right="rptend"` sans `<barLine>`, `finalize` saute la fin de reprise | `<barLine form="rptend"/>` + segment `EndBarLine` à la relecture | corrigé |

**Aucun des neuf résidus n'est une limite du format MEI 5.1.** Les deux
porteurs sont standards et validés par la RNG locale
`/home/jacques/programmes/musique/specs/mei/mei-all-5.1.rng` :

- `<instrDef @label>` : `mei_instrDef` (:17258-17275) admet
  `mei_att.labelled.attributes` (:17263), dont `@label` est un `data.string`
  libre (:20990-21000). `@midi.instrnum` (:17034-17041) ne donne qu'un
  programme GM et le `<label>` lisible ne distingue pas `voice` de
  `voice.vocals` ni `Klavier` du piano GM. Le porteur privé
  `@type="mscore-instrument-*"` n'est pas réintroduit (`mei.md` §15.3).
- `<barLine @form>` : `mei_barLine` + `data.BARRENDITION`, la valeur `rptend`
  étant celle de `Convert::barlineToMEI` (`meiconverter.cpp:604`,
  `scoretk-mei-common/src/convert.rs:196-210`). L'élément reste dans la couche,
  en fin de mesure, où MEI le place par défaut (Guidelines §4.2.6). Les
  références MuseScore 4.7.4 n'ont que `@right` et aucun `<barLine>` : leur
  mesure d'import n'est pas modifiée.

Tests réduits écrits rouges avant correctif dans `crates/scoretk/tests/mei_residus.rs` :
`instrument_ids_survive_the_mei_round_trip` (deux cas, id exact et paramètres
MIDI) et `end_repeat_bar_line_segment_survives_the_mei_round_trip` (segment
`EndBarLine` + `barline-end` au même tick). Le test unitaire
`instr_def_carries_instrument_identity_when_enabled` de l'écrivain a été mis
à jour : il attestait la perte (`voice`), il atteste maintenant la conservation
(`voice.vocals`).

| Étape | Corpus 20 fichiers | Manquants | Objets en excès |
| --- | ---: | ---: | ---: |
| Avant | 2 010/2 024 (**99,31 %**) | 9 + 5 Morandi normalisés | 56 |
| Après correction `instrument` | 2 017/2 024 (**99,65 %**) | 2 + 5 | 56 |
| Après correction `barline` | 2 019/2 024 (**99,75 %**) | 5 (tous normalisés) | 56 |

Après normalisation de §7 point 1, le corpus est à **2 019/2 019 = 100 %** et
Morandi reste à 561/561 (100 %). Mesuré sur le commit parent `e57cc312` avec
le même outil, le taux d'aller-retour MEI des 56 partitions (`layer_coverage.rs`)
passe de **99,52 %** à **99,74 %** (essentiel 100 %) ; l'import des références
reste à 87,74 %, la conformité normalisée à 93,73 % (3 764/4 016) et les 130
encodages officiels à 99,99 %, avant et après.

Validation : `cargo test -p scoretk-mei-common -p scoretk-mei-import
-p scoretk-mei-export`, `cargo test --workspace --no-fail-fast`,
`cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all --
--check` ; trois exports représentatifs (répétition, instrument GM, instrument
non catalogué) validés par `jing` contre `mei-all-5.1.rng` (3/3). Les objets
en excès mesurés sont inchangés (56).
