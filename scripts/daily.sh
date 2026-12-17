#!/usr/bin/env bash
# Runs the daily signal; called by the Windows Task Scheduler through WSL.
# The only extra argument accepted is --dry-run (a test that saves and
# sends nothing). Anything else is refused before running, so a typo
# can never turn into a real run with notify and publishing.
set -uo pipefail
cd "$(dirname "$0")/.."
mkdir -p data/live
dry_run=0
for arg in "$@"; do
  if [ "$arg" = "--dry-run" ]; then
    dry_run=1
  else
    echo "=== $(date -Is) daily recusado: argumento desconhecido '$arg' (so --dry-run) ===" >> data/live/run.log
    echo "argumento desconhecido: $arg (so --dry-run)" >&2
    exit 2
  fi
done
# One run at a time: a late scheduled run overlapping a manual one
# would duplicate Telegram, collection rows and publishing.
exec 9>data/live/daily.lock
if command -v flock >/dev/null 2>&1; then
  if ! flock -n 9; then
    echo "=== $(date -Is) daily pulado: outra rodada ja esta rodando ===" >> data/live/run.log
    exit 0
  fi
else
  echo "=== $(date -Is) warning: flock nao encontrado, rodada sem trava ===" >> data/live/run.log
fi
# A pull alone does not change what runs: this script executes the
# compiled binary. Rebuild when the source is newer than the binary,
# so merged code reaches the daily run without a manual build step.
# Every outcome lands in the log, including cargo missing from the
# scheduled task's PATH. A failed build never stops the run: the old
# binary still runs.
{
  if ! command -v cargo >/dev/null 2>&1; then
    echo "=== build $(date -Is): warning: cargo nao encontrado no PATH, rodando com o binario existente ==="
  elif [ ! -x target/release/tp ] || \
       [ -n "$(find crates Cargo.toml Cargo.lock -newer target/release/tp -print -quit 2>/dev/null)" ]; then
    echo "=== build $(date -Is): codigo mais novo que o binario, recompilando ==="
    timeout 20m cargo build -q --release || echo "warning: build falhou ou estourou 20m, rodando com o binario anterior"
  else
    echo "=== build $(date -Is): binario ja esta atualizado ==="
  fi
} >> data/live/run.log 2>&1
overall=0
{
  echo "=== $(date -Is) ==="
  code=0
  if [ "$dry_run" -eq 1 ]; then
    timeout 30m ./target/release/tp daily --capital 2200 --dry-run || code=$?
  else
    timeout 30m ./target/release/tp daily --notify --capital 2200 || code=$?
  fi
  echo "=== end $(date -Is), exit code $code ==="
  [ "$code" -ne 0 ] && overall=$code
  if [ "$dry_run" -eq 0 ]; then
    # Mercados tab and US stock trades (stocks close before 21:15 Brasília),
    # stages to Telegram; its failure never touches the daily report above.
    mcode=0
    timeout 10m ./target/release/tp markets --notify || mcode=$?
    echo "=== markets end $(date -Is), exit code $mcode ==="
    [ "$mcode" -ne 0 ] && overall=$mcode
    # Solana long tail (CoinGecko daily candles close at 00:00 UTC, 21:00
    # Brasília): the gap buy with the trend, its paper book and receipts.
    lcode=0
    timeout 15m ./target/release/tp longtail live --notify || lcode=$?
    echo "=== longtail end $(date -Is), exit code $lcode ==="
    [ "$lcode" -ne 0 ] && overall=$lcode
    # The day's receipts to Solana devnet, once `tp longtail chain init` ran.
    if [[ -f config/longtail_onchain.txt ]]; then
      ccode=0
      timeout 10m ./target/release/tp longtail chain sync || ccode=$?
      echo "=== chain sync end $(date -Is), exit code $ccode ==="
      [ "$ccode" -ne 0 ] && overall=$ccode
    fi
  fi
  echo "=== daily fim $(date -Is), exit code geral $overall ==="
} >> data/live/run.log 2>&1
# The Windows scheduler must see failure as failure.
exit "$overall"
