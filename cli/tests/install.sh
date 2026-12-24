#!/bin/sh
# Usage: sh tests/install.sh target/debug/agent, from cli/. No package manager, network or real HOME.
set -eu
binary=${1:?provide the built agent executable}
[ -x "$binary" ]
root=$(mktemp -d "${TMPDIR:-/tmp}/agent-install-test.XXXXXX")
trap 'rm -rf "$root"' EXIT
tools="$root/path"
mkdir "$tools"
case $(uname -s) in
  Darwin) os=macos ;;
  Linux) os=linux ;;
  *) exit 1 ;;
esac
case $(uname -m) in
  arm64|aarch64) arch=aarch64 ;;
  x86_64) arch=x86_64 ;;
  *) exit 1 ;;
esac

for tool in uname mkdir mktemp rm mv chmod cut id ls; do
  ln -s "$(command -v "$tool")" "$tools/$tool"
done
ln -s /usr/bin/awk "$tools/awk"
if command -v sha256sum >/dev/null; then
  ln -s "$(command -v sha256sum)" "$tools/sha256sum"
  digest=$(sha256sum "$binary")
else
  ln -s "$(command -v shasum)" "$tools/shasum"
  digest=$(shasum -a 256 "$binary")
fi
cat > "$tools/curl" <<'STUB'
#!/bin/sh
case "$2" in
  */SHA256SUMS) printf '%s  %s\n' "$DIGEST" "$ASSET" ;;
  */"$ASSET") /bin/cp "$BINARY" "$4" ;;
  *) echo "$2" >> "$HOME/downloads"; exit 22 ;;
esac
STUB
cat > "$tools/brew" <<'STUB'
#!/bin/sh
echo "$*" >> "$HOME/packages"
exit 1
STUB
chmod +x "$tools/brew" "$tools/curl"
ln -s brew "$tools/apt-get"
ln -s brew "$tools/sudo"

install_agent() {
  expected=$1
  shift
  env -i HOME="$root" PATH="$tools" DIGEST="$expected" ASSET="agent-$os-$arch" BINARY="$binary" \
    AGENT_INSTALL_DIR="$root/bin with spaces" AGENT_INSTALL_BLOOD=0 "$@" \
    /bin/sh ../site/install.sh >"$root/log" 2>&1
}

for mode in none core all default; do
  rm -f "$root/packages" "$root/downloads"
  set --
  if [ "$mode" != default ]; then set -- "AGENT_INSTALL_DEPS=$mode"; fi
  install_agent "${digest%% *}" "$@" || { cat "$root/log"; exit 1; }
  cmp "$binary" "$root/bin with spaces/agent"
  grep -q '^Installed ' "$root/log"
  case $mode in
    none) [ ! -e "$root/packages" ] && [ ! -e "$root/downloads" ] || exit 1 ;;
    *)
      for tool in git bash grep bun rg fd; do
        grep -q "could not install $tool automatically" "$root/log"
      done
      if [ "$mode" = core ]; then
        if grep -q 'ffmpeg' "$root/packages"; then exit 1; fi
      else
        for tool in pdftotext ffmpeg yt-dlp ssh rsync; do
          grep -q "could not install $tool automatically" "$root/log"
        done
        # Homebrew's own names for them; its stub refuses each.
        if [ "$os" = macos ]; then
          for pkg in git bash grep poppler ffmpeg yt-dlp openssh rsync; do
            grep -qx "install $pkg" "$root/packages"
          done
        fi
      fi ;;
  esac
  echo "ok $mode"
done

printf 'existing install' > "$root/bin with spaces/agent"
rm -f "$root/packages" "$root/downloads"
if install_agent wrong; then exit 1; fi
grep -q 'does not match' "$root/log"
[ "$(cat "$root/bin with spaces/agent")" = 'existing install' ]
[ ! -e "$root/packages" ]
[ ! -e "$root/downloads" ]
echo 'ok failed verification preserves existing install'
