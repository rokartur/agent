#!/bin/bash
# Start w tle: ssh studio bash -s < start.sh. Zatrzymanie: ssh studio bash -s < stop.sh
base=/tmp/ade-t3-6517.S7fUck/reference-data
[ -s "$base/logs/app.pid" ] && kill -0 "$(cat "$base/logs/app.pid")" 2>/dev/null && { echo "już działa $(cat "$base/logs/app.pid")"; exit 0; }
nohup /bin/zsh -f "$base/tools/launch.zsh" > "$base/logs/app.log" 2>&1 &
echo $! > "$base/logs/app.pid"
sleep 1; echo "pid $(cat "$base/logs/app.pid")"
