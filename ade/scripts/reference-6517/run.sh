#!/bin/bash
# Uruchamia skrypt narzędzi na Studio: ./run.sh ses01.cjs [argumenty]
# (Node na Studio, z modułami Playwright z $d/src/ade/web; helper $d/cdp.cjs pozostaje nietknięty.)
t=/tmp/ade-t3-6517.S7fUck/reference-data/tools
script=$1; shift
ssh studio "cd /tmp/ade-t3-6517.S7fUck/src/ade/web && /opt/homebrew/bin/node $t/$script $*" 2>&1 | grep -v "mux_client\|ControlSocket"
