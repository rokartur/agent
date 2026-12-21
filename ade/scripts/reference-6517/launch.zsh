#!/bin/zsh
# Uruchamia JEDNĄ kopię prawdziwego T3 Code (Nightly) 6517 na prywatnym HOME. Tylko Studio.
# Porty: serwer 26171, CDP 26173. Nie dotyka ref-home ani CDP 26153.
h=/tmp/ade-t3-6517.S7fUck/reference-data/home
mkdir -p "$h/tmp"
exec env -i HOME="$h" CFFIXED_USER_HOME="$h" T3CODE_HOME="$h/.t3" T3CODE_DISABLE_AUTO_UPDATE=true DO_NOT_TRACK=1 T3CODE_PORT=26171 SHELL=/bin/sh PATH="$h/bin:/usr/bin:/bin:/usr/sbin:/sbin" TMPDIR="$h/tmp/" LANG=en_US.UTF-8 LC_ALL=en_US.UTF-8 "/tmp/ade-t3-6517.S7fUck/T3 Code (Nightly).app/Contents/MacOS/T3 Code (Nightly)" --user-data-dir="$h/Library/Application Support/t3code-v2" --remote-debugging-address=127.0.0.1 --remote-debugging-port=26173 --use-mock-keychain --lang=en-US
