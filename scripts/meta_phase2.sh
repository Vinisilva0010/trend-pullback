#!/usr/bin/env bash
# Meta-labeling phase 2 (research/meta-labeling.md): writes the trades on the
# pre-registered fixed history (from 2016-01-01), installs the Python tools in
# a virtual environment inside the project (research/.venv; nothing global
# changes) and runs the models on the period until Oct 2024 only.
# Output: meta-resultado.txt in the repository root.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build -q --release
./target/release/tp signals-export --from 2016-01-01 | grep -v " dias, "

if [ ! -x research/.venv/bin/python ]; then
  if ! python3 -m venv research/.venv; then
    echo "O python3 não conseguiu criar o ambiente virtual (falta o pacote python3-venv). Nada foi instalado." >&2
    exit 1
  fi
fi
research/.venv/bin/pip install -q -r research/requirements.txt
research/.venv/bin/python -m pytest -q research
research/.venv/bin/python research/meta_label.py --out meta-resultado.txt
