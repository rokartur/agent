#!/bin/bash
# Zamyka wyłącznie naszą kopię (pid z reference-data), nigdy procesów rodzica.
base=/tmp/ade-t3-6517.S7fUck/reference-data
pid=$(cat "$base/logs/app.pid" 2>/dev/null || true)
[ -n "$pid" ] || { echo "brak pid"; exit 0; }
pkill -TERM -P "$pid" 2>/dev/null || true
kill -TERM "$pid" 2>/dev/null || true
sleep 3
kill -0 "$pid" 2>/dev/null && kill -KILL "$pid" 2>/dev/null
rm -f "$base/logs/app.pid"; echo stopped
