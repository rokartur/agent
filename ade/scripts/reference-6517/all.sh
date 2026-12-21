#!/bin/bash
# Pełny, powtarzalny przebieg wzorca 6517 NA STUDIO (uruchamiaj tam: ssh studio bash -s < all.sh
# albo skopiuj z push.sh i wywołaj tools/all.sh). Jedna aplikacja naraz, czysty HOME za każdym razem.
# Wymaga cichego Studio: jeden przebieg to ok. 15 minut CEF + Playwright.
set -euo pipefail
d=/tmp/ade-t3-6517.S7fUck
b=$d/reference-data
t=$b/tools
run() { (cd "$d/src/ade/web" && /opt/homebrew/bin/node "$t/$1" "${@:2}"); }

bash "$t/stop.sh" || true
rm -rf "$b/home" "$b/workspace" "$b/logs" "$b/shots"
bash "$t/setup.sh"
bash "$t/start.sh"
sleep 25
run bootstrap.cjs
run ses01.cjs
for s in long stream deny error menu diff terminal; do run states.cjs "$s"; done
bash "$t/stop.sh"
ls "$b/shots" | wc -l
