#!/usr/bin/env bash
# A user with a home folder of their own, a GNOME desktop, and the package unpacked as a download is.
set -euo pipefail
session=$1
export DEBIAN_FRONTEND=noninteractive
# GitHub sets the runner's own XDG_CONFIG_HOME for every login.
sed -i "/XDG_CONFIG_HOME/d" /etc/environment
uname -r; sysctl kernel.apparmor_restrict_unprivileged_userns kernel.unprivileged_userns_clone || true
apt-get update -q
# What the package links, against what a stock desktop install has.
mkdir -p /tmp/ldd && tar -xzf /tmp/pkg/ADE-linux-x86_64.tar.gz -C /tmp/ldd
(ldd /tmp/ldd/ADE/ade-tauri /tmp/ldd/ADE/libcef.so | awk '/not found/' | sort -u) || true
apt-get install -y -q --no-install-recommends ubuntu-session ubuntu-settings yaru-theme-gtk yaru-theme-icon yaru-theme-gnome-shell fonts-ubuntu fonts-noto-cjk libnotify-bin gnome-shell gnome-session-bin gnome-shell-extension-ubuntu-dock \
  gnome-shell-extension-appindicator nautilus gnome-text-editor xdg-desktop-portal-gnome xdg-desktop-portal-gtk xwayland xvfb \
  xdotool x11-utils wl-clipboard xclip ibus ibus-gtk4 ibus-libpinyin python3-gi gir1.2-gtk-4.0 python3-websocket python3-pil \
  gnome-keyring xdg-utils desktop-file-utils gnome-control-center gnome-settings-daemon dbus-user-session dbus-x11 at-spi2-core \
  libgtk-4-1 libnss3 libasound2t64 libgbm1 pulseaudio-utils jq mesa-utils > /tmp/apt.log 2>&1 || { tail -40 /tmp/apt.log; exit 1; }
echo "--- still missing after the desktop:"
(ldd /tmp/ldd/ADE/ade-tauri /tmp/ldd/ADE/libcef.so | awk '/not found/' | sort -u) || true
echo "--- packages it links and not in ubuntu-desktop-minimal:"
apt-cache depends --recurse --no-suggests --no-conflicts --no-breaks --no-replaces --no-enhances ubuntu-desktop-minimal | grep -E '^\w' | sort -u > /tmp/closure
for lib in $(ldd /tmp/ldd/ADE/ade-tauri /tmp/ldd/ADE/libcef.so | awk '$2=="=>" && $3 ~ /^\// {print $3}' | sort -u); do
  dpkg -S "$(readlink -f "$lib")" 2>/dev/null || dpkg -S "*/$(basename "$lib")" 2>/dev/null | head -1 || true
done | cut -d: -f1 | sort -u > /tmp/linked || true
echo "LINKED: $(tr "\n" " " < /tmp/linked)"
while read -r p; do grep -qx "$p" /tmp/closure || echo "NOT IN DESKTOP: $p"; done < /tmp/linked
useradd -m -s /bin/bash tester
echo 'tester:tester' | chpasswd
loginctl enable-linger tester
install -d -o tester -g tester /home/tester/out /home/tester/apps /home/tester/work
cp -r trial /home/tester/trial
sudo -u tester tar -xzf /tmp/pkg/ADE-linux-x86_64.tar.gz -C /home/tester/apps
ls -la /home/tester/apps/ADE | head -40
gnome-shell --version; cat /etc/os-release | head -4
