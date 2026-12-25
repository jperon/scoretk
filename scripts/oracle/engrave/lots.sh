#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
#
# Copyright (C) 2026 jperon
#
# This program is free software: you can redistribute it and/or modify it
# under the terms of the GNU General Public License version 3 as published by
# the Free Software Foundation.
#
# This program is distributed in the hope that it will be useful, but WITHOUT
# ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or
# FITNESS FOR A PARTICULAR PURPOSE. See the GNU General Public License for
# more details.
#
# You should have received a copy of the GNU General Public License along with
# this program. If not, see the LICENSE file at the root of this repository or
# <https://www.gnu.org/licenses/gpl-3.0.html>.

# Sélectionne **tous** les fichiers `.mscx` du corpus, y compris les partitions
# à plusieurs portées. Depuis P5, le graveur accepte toutes les portées
# visibles de la partition principale ; les fichiers encore en échec sont
# comptés comme tels dans l'oracle, jamais exclus du dénominateur.
#
# S'y ajoutent les partitions synthétiques `signes/signe-*.mscx` : le corpus
# contient trop peu de signes pour les mesurer. compare.py les totalise à part.
#
# Usage : scripts/oracle/engrave/lots.sh <dossier-de-sortie> [--leland]
#
# Avec --leland, chaque fichier est copié dans <out>/src/<nom>.mscx avec
# `musicalSymbolFont` = Leland et `musicalTextFont` = Leland Text dans le
# <Style> de la partition principale (force_leland.py) ; corpus.txt liste ces
# copies. Sans l'option, le comportement est inchangé.

set -euo pipefail

OUT=${1:?dossier de sortie exigé}
LELAND=${2:-}
if [[ -n $LELAND && $LELAND != "--leland" ]] || [[ $# -gt 2 ]]; then
  echo "usage : $0 <dossier-de-sortie> [--leland]" >&2
  exit 2
fi
DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$DIR/../../.." && pwd)
mkdir -p "$OUT/lots"
: > "$OUT/lots/corpus.txt"
if [[ $LELAND == "--leland" ]]; then
  mkdir -p "$OUT/src"
fi

for dir in "$ROOT/tests/corpus/v3" "$ROOT/tests/corpus/v4" \
    "$ROOT/scripts/oracle/engrave/signes"; do
  [[ -d "$dir" ]] || continue
  for file in "$dir"/*.mscx; do
    [[ -f "$file" ]] || continue
    if [[ $LELAND == "--leland" ]]; then
      name=$(basename "$file")
      dest="$OUT/src/$name"
      python3 -I "$DIR/force_leland.py" "$file" "$dest"
      printf '%s\n' "$dest" >> "$OUT/lots/corpus.txt"
    else
      printf '%s\n' "$file" >> "$OUT/lots/corpus.txt"
    fi
  done
done
if [[ $LELAND == "--leland" ]]; then
  printf 'lots %s fichiers (toutes portées confondues, Leland imposé)\n' \
    "$(wc -l < "$OUT/lots/corpus.txt")"
else
  printf 'lots %s fichiers (toutes portées confondues)\n' "$(wc -l < "$OUT/lots/corpus.txt")"
fi
