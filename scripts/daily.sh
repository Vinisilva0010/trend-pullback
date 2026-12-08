#!/usr/bin/env bash
# Runs the daily signal; called by the Windows Task Scheduler through WSL.
# Extra arguments are passed through (for example --dry-run for a test).
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p data/live
{
  echo "=== $(date -Is) ==="
  code=0
  ./target/release/tp daily --notify --capital 2200 "$@" || code=$?
  echo "=== end $(date -Is), exit code $code ==="
  # Mercados tab and US stock trades (stocks close before 21:15 Brasília),
  # stages to Telegram; its failure never
  # touches the daily report above.
  if [[ " $* " != *" --dry-run "* ]]; then
    mcode=0
    timeout 10m ./target/release/tp markets --notify || mcode=$?
        echo "=== markets end $(date -Is), exit code $mcode ==="
    # Solana long tail (CoinGecko daily candles close at 00:00 UTC, 21:00
    # Brasília): the gap buy with the trend, its paper book and receipts.
    lcode=0
    timeout 15m ./target/release/tp longtail live --notify || lcode=$?
        echo "=== longtail end $(date -Is), exit code $lcode ==="
    # The day's receipts to Solana devnet, once `tp longtail chain init` ran.
    if [[ -f config/longtail_onchain.txt ]]; then
      ccode=0
      timeout 10m ./target/release/tp longtail chain sync || ccode=$?
      echo "=== chain sync end $(date -Is), exit code $ccode ==="
    fi
  fi
} >> data/live/run.log 2>&1
