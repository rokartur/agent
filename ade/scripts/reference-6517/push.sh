#!/bin/bash
# Kopiuje narzędzia na Studio (lokalnie nic nie uruchamia): ./push.sh
set -e
cd "$(dirname "$0")"
for f in *.mjs *.cjs *.sh *.zsh; do
  ssh studio "cat > /tmp/ade-t3-6517.S7fUck/reference-data/tools/$f" < "$f" 2>&1 | grep -v "mux_client\|ControlSocket" || true
done
ssh studio 'chmod +x /tmp/ade-t3-6517.S7fUck/reference-data/tools/*.sh' 2>&1 | grep -v "mux_client\|ControlSocket" || true
