#!/usr/bin/env bash
# Meta-labeling phases 1 and 2 (research/meta-labeling.md).
# Phase 1: the two US stock setups on a fixed history, from the pre-registered
# 2016-01-01 (and, as information only, 2015-01-01 and 2017-01-01).
# Phase 2: the models on the 2016 trades, period until Oct 2024 only, in a
# virtual environment inside the project (research/.venv; nothing global
# changes). Writes fase1-resultado.txt and meta-resultado.txt in the root.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build -q --release
{
  for d in 2015-01-01 2017-01-01; do
    echo "== Informação: começo em $d =="
    ./target/release/tp signals-export --dry-run --from "$d" | grep -v " dias, "
  done
  echo "== Começo registrado antes: 2016-01-01 =="
  ./target/release/tp signals-export --from 2016-01-01 | grep -v " dias, "
} | tee fase1-resultado.txt

if [ ! -x research/.venv/bin/python ]; then
  if ! python3 -m venv research/.venv; then
    echo "O python3 não conseguiu criar o ambiente virtual (falta o pacote python3-venv). Nada foi instalado." >&2
    exit 1
  fi
fi
research/.venv/bin/pip install -q -r research/requirements.txt
research/.venv/bin/python -m pytest -q -p no:warnings research
research/.venv/bin/python -W ignore research/meta_label.py --out meta-resultado.txt
