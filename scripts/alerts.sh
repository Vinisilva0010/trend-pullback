#!/usr/bin/env bash
# Hourly alerts; called by the Windows Task Scheduler through WSL.
# A run is cut at 9 minutes (the Windows task stops at 10) so a stuck network request cannot pile up runs;
# the end line records the exit code (124 means it was cut).
set -uo pipefail
cd "$(dirname "$0")/.."
mkdir -p data/live
# One run at a time, so an overlap cannot duplicate Telegram alerts.
exec 9>data/live/alerts.lock
if command -v flock >/dev/null 2>&1 && ! flock -n 9; then
  echo "=== $(date -Is) alerts pulado: outra rodada ja esta rodando ===" >> data/live/alerts.log
  exit 0
fi
{
  echo "=== $(date -Is) ==="
  code=0
  timeout 9m ./target/release/tp alerts --notify "$@" || code=$?
  echo "=== end $(date -Is), exit code $code ==="
} >> data/live/alerts.log 2>&1
exit "$code"
