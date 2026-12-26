#!/bin/bash
# Runs in xvfb-run and dbus-run-session: a window manager, Orca and the test.
set -x
XDG_RUNTIME_DIR=$(mktemp -d)
export XDG_RUNTIME_DIR
chmod 700 "$XDG_RUNTIME_DIR"
mkdir -p "$HOME/.config/speech-dispatcher"
sed -e 's/^#* *LogLevel .*/LogLevel 5/' -e '/^#* *DefaultModule /d' /etc/speech-dispatcher/speechd.conf > "$HOME/.config/speech-dispatcher/speechd.conf"
printf 'AddModule "dummy" "sd_dummy" ""\nDefaultModule dummy\n' >> "$HOME/.config/speech-dispatcher/speechd.conf"
openbox &
pulseaudio --start --exit-idle-time=-1
pactl load-module module-null-sink sink_name=out
sleep 2
gsettings get org.gnome.desktop.interface toolkit-accessibility
orca --debug-file="$ADE_READER_OUT/orca.log" > "$ADE_READER_OUT/orca.out" 2>&1 &
sleep 8
gsettings get org.gnome.desktop.interface toolkit-accessibility
cd web || exit 1
bun run e2e readers.e2e.ts -g probe
code=$?
pkill -f bin/orca
sleep 1
cp -r "$XDG_RUNTIME_DIR/speech-dispatcher/log" "$ADE_READER_OUT/speechd"
exit $code
