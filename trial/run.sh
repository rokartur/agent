#!/usr/bin/env bash
set -uxo pipefail
session=$1
uid=$(id -u tester)
units=/home/tester/.config/systemd/user
set +x; as() { sudo -u tester env -i -C /home/tester HOME=/home/tester USER=tester LANG=en_US.UTF-8 PATH=/usr/local/bin:/usr/bin:/bin XDG_RUNTIME_DIR=/run/user/$uid DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$uid/bus SESSION=$session LOGNAME=tester SHELL=/bin/bash "$@"; }
locale-gen en_US.UTF-8 pl_PL.UTF-8 > /dev/null 2>&1
for kind in wayland x11; do
  as mkdir -p "$units/org.gnome.Shell@$kind.service.d"
  extra="--unsafe-mode"; [ $kind = wayland ] && extra="--headless --unsafe-mode --virtual-monitor 1600x1000"
  printf '[Service]\nExecStart=\nExecStart=/usr/bin/gnome-shell %s\nTimeoutStartSec=90\n' "$extra" | as tee "$units/org.gnome.Shell@$kind.service.d/trial.conf"
done
cat /usr/lib/systemd/user/org.gnome.Shell@$session.service
as systemctl --user daemon-reload
env=(XDG_SESSION_TYPE=$session XDG_SESSION_CLASS=user XDG_CURRENT_DESKTOP=ubuntu:GNOME XDG_SESSION_DESKTOP=ubuntu DESKTOP_SESSION=ubuntu GNOME_SHELL_SESSION_MODE=ubuntu LANG=en_US.UTF-8 XDG_DATA_DIRS=/usr/share/ubuntu:/usr/local/share:/usr/share)
if [ $session = x11 ]; then
  sudo -u tester Xvfb :10 -screen 0 1600x1000x24 +extension GLX +render -noreset > /home/tester/out/xvfb.log 2>&1 &
  sleep 2; env+=(DISPLAY=:10)
fi
as gsettings set org.gnome.desktop.session idle-delay 0
as gsettings set org.gnome.desktop.screensaver lock-enabled false
as touch /home/tester/.config/gnome-initial-setup-done
systemd-run --unit=ade-session --uid=tester --working-directory=/home/tester -p PAMName=login -p TTYPath=/dev/tty7 -p StandardOutput=journal -p StandardError=journal \
  $(printf -- '-E %s ' "${env[@]}") /usr/bin/gnome-session --session=ubuntu
for _ in $(seq 60); do as gdbus call --session --dest org.gnome.Shell --object-path /org/gnome/Shell --method org.gnome.Shell.Eval '1+1' 2>/dev/null | grep -q 2 && break; sleep 1; done
sleep 5
as systemctl --user --failed --no-pager
as systemctl --user show-environment
loginctl list-sessions --no-pager
# What pam_gnome_keyring does at a login with a password.
printf tester | as gnome-keyring-daemon --replace --unlock --components=secrets > /dev/null 2>&1; sleep 1
as python3 /home/tester/trial/start.py > /home/tester/out/start.log 2>&1 < /dev/null; cat /home/tester/out/start.log
echo 'abi <abi/4.0>, profile agent-app "/home/tester/apps/ADE/ade-tauri" flags=(unconfined) { userns, }' | tee /etc/apparmor.d/agent-app && apparmor_parser -r /etc/apparmor.d/agent-app
as rm -rf /home/tester/.agents
as timeout 1200 python3 /home/tester/trial/trial.py > /home/tester/out/trial.log 2>&1 < /dev/null; cat /home/tester/out/trial.log
