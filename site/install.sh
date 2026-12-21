#!/bin/sh
# Installs the latest agent release: curl -fsSL https://agent.rokartur.com/install.sh | sh
set -eu

has() {
  command -v "$1" >/dev/null 2>&1 || return 1
  # A fresh macOS installation ships a git launcher without the developer tools.
  if [ "$1" = git ] && [ "$os" = macos ] && [ "$(command -v git)" = /usr/bin/git ]; then
    xcode-select -p >/dev/null 2>&1
  fi
}

checksum() {
  if has sha256sum; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1
}

# Install a single executable without requiring Homebrew or root.
portable() (
  tool=$1
  if has "$tool" || [ -x "$dir/$tool" ]; then return 0; fi
  echo "Installing $tool in $dir"
  archive="$scratch/${2##*/}"
  curl -fsSL "https://github.com/$2" -o "$archive" || return 1
  [ "$(checksum "$archive")" = "$3" ] || { echo "agent: invalid checksum for $tool" >&2; return 1; }
  case "$archive" in
    *.zip) unzip -p "$archive" "*/$tool" ;;
    *) tar -xOzf "$archive" "$(basename "$archive" .tar.gz)/$tool" ;;
  esac > "$scratch/$tool" || return 1
  chmod 755 "$scratch/$tool" && "$scratch/$tool" --version >/dev/null && mv "$scratch/$tool" "$dir/$tool"
)

package() {
  if has "$1"; then return; fi
  pkg=${2:-$1}
  case "$manager:$1" in
    brew:pdftotext | pacman:pdftotext) pkg=poppler ;;
    dnf:magick) pkg=ImageMagick ;;
    apt-get:ssh | apk:ssh) pkg=openssh-client ;;
    dnf:ssh) pkg=openssh-clients ;;
    :*) return 1 ;;
  esac
  echo "Installing $pkg"
  case "$manager" in
    brew) brew install "$pkg" ;;
    apt-get) $sudo apt-get install -y --no-install-recommends "$pkg" ;;
    dnf) $sudo dnf install -y "$pkg" ;;
    pacman) $sudo pacman -S --needed --noconfirm "$pkg" ;;
    apk) $sudo apk add "$pkg" ;;
    *) return 1 ;;
  esac
}

# Private tools for Agent. Keep the system commands available for fallback.
blood_tool() (
  tool=$1
  version=$2
  archive="$tool-$version-$platform.tar.gz"
  dest="$blood/bin/$tool"
  if [ -x "$dest" ] && "$dest" --version >/dev/null 2>&1; then return 0; fi
  echo "Installing $tool $version for Agent"
  curl --proto '=https' --proto-redir '=https' -fsSL --connect-timeout 10 --max-time 60 \
    "https://blood-lang.org/releases/$tool/v$version/$archive" -o "$scratch/$archive" || return 1
  [ "$(checksum "$scratch/$archive")" = "$3" ] || return 1
  tar -xOzf "$scratch/$archive" "$tool" > "$scratch/$tool" || return 1
  chmod 755 "$scratch/$tool" && "$scratch/$tool" --version >/dev/null && mv "$scratch/$tool" "$dest"
)

install_blood() (
  [ "${AGENT_INSTALL_BLOOD:-1}" != 0 ] || return 0
  case "$os-$arch" in
    macos-aarch64) platform=macos-arm64 ;;
    macos-x86_64) [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || true)" = 1 ] || return 0; platform=macos-arm64 ;;
    linux-aarch64) platform=linux-arm64 ;;
    linux-x86_64) platform=linux-x86_64-baseline ;;
    *) return 0 ;;
  esac
  if [ "$os" = linux ] && ! getconf GNU_LIBC_VERSION >/dev/null 2>&1; then return 0; fi
  blood="$(cd "$dir" && pwd -P)/.agent-blood"
  mkdir -p "$blood/bin" || return 1
  case "$platform" in
    macos-arm64)
      blood_tool bgrep 0.1.7 703ec8375514d3df9766e55b6d1fb4808be2fe4a436f2adfa0be6fab77621880 || warn bgrep
      blood_tool bfd 0.1.2 98f58a5f0cd5b16379774e23f280b5c733b6664d188457c47eda6b57d6185a07 || warn bfd
      blood_tool bdu 0.1.1 a38e2f7dbdbd5981c7fcfeecd1b9e95b36fbba3410e3356ab765a8fdd3b3203e || warn bdu
      blood_tool bjq 0.1.1 925d9e7f916bc19da97105fc5376711c7f9c6b9102b64bdc4a0285b6b08f550f || warn bjq
      blood_tool bawk 0.1.1 769563443294f135e85c322ff4a4e6b79a1f6188ca4f543e85c234d59cece025 || warn bawk
      blood_tool blood-tools 0.2.0 63c5a5765ef1847f95c499aa370a7d18fc9eab59935908a6d5c3c1e6873fd03c || warn blood-tools
      ;;
    linux-arm64)
      blood_tool bgrep 0.1.7 43a42d64d1d865c31e8c68d7f28cbd7e5e68468a47aa822eaf2ba8f5c8079907 || warn bgrep
      blood_tool bfd 0.1.2 c5345c3eaa4f64775d0448458c535bd2e4873c5e5d24878a80ca5e05e8e024da || warn bfd
      blood_tool bdu 0.1.1 078f9fe417faf4319e95432f9f8f04b51c0883d63dbf4e1b01708f351644f2ca || warn bdu
      blood_tool bjq 0.1.1 0cdde2d0d8165cd9e4465078700ba9a6cd37ab0f255ae63d45ad14d11d9be26d || warn bjq
      blood_tool bawk 0.1.1 0901611f1458dee32495c1066779bf5f1b74588948dfce0a4f5b94f6519cfc8d || warn bawk
      blood_tool blood-tools 0.2.0 e9c29c2a842d753bac059e9839947cc50ff3741e878793fd08370c1107887a8f || warn blood-tools
      ;;
    linux-x86_64-baseline)
      blood_tool bgrep 0.1.7 a90b04b757c5e06066c7af1ce5783b796010681f3ec817fd2c4b42e4e2b57d59 || warn bgrep
      blood_tool bfd 0.1.2 4db5411ac587ff0eb314d0e1d683ceca46796c8e52d0ea0df933fe425297690a || warn bfd
      blood_tool bdu 0.1.1 5879248182be54f8ea2aa17616d3e53dd4891d4c562f17df71a803e68275e59d || warn bdu
      blood_tool bjq 0.1.1 d1e54ee9a7af3a09183441ece842d0d402009f4b74042980a74ee575477f2852 || warn bjq
      blood_tool bawk 0.1.1 d811d127d51830664fe3a366c9a8943dde49625a77b6d51809f9168343b9a0a4 || warn bawk
      blood_tool blood-tools 0.2.0 c725c78a6db08f48ca5ea067e063368095369ce82f33e514a53f746a0673c8c4 || warn blood-tools
      ;;
  esac
  [ -x "$blood/bin/blood-tools" ] || return 1
  PATH="$blood/bin:$PATH" "$blood/bin/blood-tools" shim --all --dir "$blood/shims"
)

dependencies() {
  manager=
  sudo=
  if [ "$os" = macos ]; then
    if has brew; then manager=brew; fi
  else
    for pm in apt-get dnf pacman apk; do
      if has "$pm"; then manager=$pm; break; fi
    done
    if [ "$(id -u)" != 0 ]; then sudo=sudo; fi
  fi
  if ! package git; then
    if [ "$os" = macos ] && has xcode-select; then
      xcode-select --install || warn git
    else
      warn git
    fi
  fi
  package bash || warn bash
  package grep || warn grep
  package tar || warn tar
  if ! has bun && [ ! -x "$dir/bun" ]; then package unzip || warn unzip; fi
  if ! has fd && [ ! -e "$dir/fd" ] && has fdfind; then
    ln -s "$(command -v fdfind)" "$dir/fd" || warn fd
  fi

  case "$os-$arch" in
    macos-aarch64)
      target=aarch64-apple-darwin
      bun_target=darwin-aarch64
      bun_sha=b5d6bc2e13caf14e57c89661e89efd073ff16165b41bfe43882616410609cd10
      rg_sha=5a145656d5067144001bfce6648767fd3254599aa736f1ffdb7fb907760b8ca1
      fd_sha=81bf98a16d3d7230e4a9123fcede243d71ea31a577113476ed43f1cdf4773162 ;;
    macos-x86_64)
      target=x86_64-apple-darwin
      bun_target=darwin-x64-baseline
      bun_sha=fb0121739a7e80e7511b6bfe4d2116422b48ba18a013acadef0c425348e95891
      rg_sha=aa9183b0e0bfac03c5818895ad18b75001c402d230063898abfe5a58cd413caa
      fd_sha=0f02e6000a8c896cd254cf4dccc7da1e604e77a32c6783609eed5e4cb07785e3 ;;
    linux-aarch64)
      target=aarch64-unknown-linux-musl
      bun_target=linux-aarch64
      bun_sha=18656a3bf0ea5641f5796ae4213b75255579a70a0fded2f337933785568cdf84
      if ls /lib/ld-musl-*.so.1 >/dev/null 2>&1; then
        bun_target=linux-aarch64-musl
        bun_sha=d655765d3a0c0fdf707e27c7aa1a4f2c84f1bbc1f759db7e6e3d3c5be414396c
      fi
      rg_sha=374f1886be881e8e8683d7107278f7af1b6017fda75eb97de71f5783f42b0110
      fd_sha=63ea52cb31586e6d98efa2f06d73d542f16c7d0c4af0f07b579aaf9714cf907a ;;
    linux-x86_64)
      target=x86_64-unknown-linux-musl
      bun_target=linux-x64-baseline
      bun_sha=dcb23a18a1c2fff12d57bcef696dbbb42eb67fde29f43816ecb595459a24c463
      if ls /lib/ld-musl-*.so.1 >/dev/null 2>&1; then
        bun_target=linux-x64-musl-baseline
        bun_sha=96fb94108eed872ff623ed39007d6b5699a83a5d0086fcfba84921c18145e3e6
      fi
      rg_sha=54268ab4643c00a290a29b0086066d64b3f56236dd805ec64629a86f9bd29fd0
      fd_sha=7e2d07fa2b8807642aaec67b7e2972a9fbe4db26fcb340a7372392db42b26694 ;;
  esac
  portable bun "oven-sh/bun/releases/download/bun-v1.4.5/bun-$bun_target.zip" "$bun_sha" || warn bun
  portable rg "BurntSushi/ripgrep/releases/download/16.0.0/ripgrep-16.0.0-$target.tar.gz" "$rg_sha" || warn rg
  portable fd "sharkdp/fd/releases/download/v10.5.2/fd-v10.5.2-$target.tar.gz" "$fd_sha" || warn fd

  install_blood || warn blood-tools
  [ "${AGENT_INSTALL_DEPS:-all}" = all ] || return 0
  if [ "$os" = linux ] && ! has convert; then
    package magick imagemagick || warn ImageMagick
  fi
  package pdftotext poppler-utils || warn pdftotext
  if has ffmpeg; then package ffprobe ffmpeg || warn ffprobe; else package ffmpeg || warn ffmpeg; fi
  package yt-dlp || warn yt-dlp
  package ssh openssh || warn ssh
  package rsync || warn rsync
  if [ "$manager" = brew ]; then package whisper-cli whisper-cpp || warn whisper-cli; fi
}

warn() { echo "agent: could not install $1 automatically. Install it manually and check PATH." >&2; }

main() {
  case "$(uname -s)" in
    Darwin) os=macos ;;
    Linux) os=linux ;;
    *) echo "agent: this script installs on macOS and Linux; on Windows run in PowerShell: irm https://agent.rokartur.com/install.ps1 | iex" >&2; exit 1 ;;
  esac
  case "$(uname -m)" in
    arm64 | aarch64) arch=aarch64 ;;
    x86_64) arch=x86_64 ;;
    *) echo "agent: unsupported CPU $(uname -m)." >&2; exit 1 ;;
  esac

  dir="${AGENT_INSTALL_DIR:-$HOME/.local/bin}"
  mkdir -p "$dir"
  scratch="$(mktemp -d "$dir/.agent-install.XXXXXX")"
  trap 'rm -rf "$scratch"' EXIT
  staged="$scratch/agent"
  curl -fsSL "https://github.com/rokartur/agent/releases/latest/download/agent-$os-$arch" -o "$staged"
  want="$(curl -fsSL "https://github.com/rokartur/agent/releases/latest/download/SHA256SUMS" | awk -v name="agent-$os-$arch" '$2 == name { print $1 }')"
  got="$(checksum "$staged")"
  if [ -z "$want" ] || [ "$want" != "$got" ]; then
    echo "agent: the download does not match its published SHA-256." >&2
    exit 1
  fi
  if [ "${AGENT_INSTALL_DEPS:-all}" != none ]; then dependencies; fi
  chmod 755 "$staged"
  mv "$staged" "$dir/agent"
  echo "Installed $("$dir/agent" --version) to $dir/agent"

  case ":$PATH:" in
    *":$dir:"*) ;;
    *) echo "Add it to PATH: export PATH=\"$dir:\$PATH\"" ;;
  esac
}

# Runs only once the whole script has arrived, so a cut-off download does nothing.
main
