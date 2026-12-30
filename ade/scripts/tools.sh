#!/usr/bin/env bash
# Puts the command-line tools the agent runs into <dir>: rg, fd and jq, and Blood's versions of them, of du and of awk
# in .agent-blood. cli/src/process.rs finds them there. The downloads stay in target/tools.
# Usage: tools.sh <macos-arm64|windows-x64|linux-x64-baseline> <dir>
set -euo pipefail
cd "$(dirname "$0")/.."
target=$1
dir=$2
blood=$dir/.agent-blood
cache=target/tools
mkdir -p "$cache" "$blood/bin"
exe=
[ "$target" != windows-x64 ] || exe=.exe

# Downloads $1, whose SHA-256 is $2, and writes its file $3 to $4. A download that is no archive is the file itself.
tool() {
    local file=$cache/${1##*/} sum
    [ -f "$file" ] || curl -fsSL --retry 3 -o "$file" "$1"
    sum=$(if command -v sha256sum > /dev/null; then sha256sum "$file"; else shasum -a 256 "$file"; fi | cut -d' ' -f1)
    if [ "$sum" != "$2" ]; then
        rm "$file"
        echo "$1 has the SHA-256 $sum, not $2" >&2
        exit 1
    fi
    case $file in
        *.tar.gz) tar -xOzf "$file" "$3" > "$4" ;;
        # GitHub's Windows runner has no unzip, macOS no 7z.
        *.zip) if command -v 7z > /dev/null; then 7z e -so "$file" "$3" > "$4"; else unzip -p "$file" "$3" > "$4"; fi ;;
        *) cp "$file" "$4" ;;
    esac
    chmod 755 "$4"
}

# Blood's tool $1 of version $2 for the system $3, whose SHA-256 is among $5 (macOS), $6 (Windows) and $7 (Linux), to $4.
blood_tool() {
    case $3 in
        macos-arm64) tool "https://anoma.ly/release/$1/files/$5/$1-$2-$3.tar.gz" "$5" "$1" "$4" ;;
        windows-x64) tool "https://anoma.ly/release/$1/files/$6/$1-$2-$3.zip" "$6" "$1.exe" "$4" ;;
        linux-x64-baseline) tool "https://anoma.ly/release/$1/files/$7/$1-$2-$3.tar.gz" "$7" "$1" "$4" ;;
    esac
}

rg=https://github.com/BurntSushi/ripgrep/releases/download/16.0.0/ripgrep-16.0.0
fd=https://github.com/sharkdp/fd/releases/download/v10.5.2/fd-v10.5.2
jq=https://github.com/jqlang/jq/releases/download/jq-1.8.2/jq
case $target in
    macos-arm64)
        tool $rg-aarch64-apple-darwin.tar.gz 5a145656d5067144001bfce6648767fd3254599aa736f1ffdb7fb907760b8ca1 ripgrep-16.0.0-aarch64-apple-darwin/rg "$dir/rg"
        tool $fd-aarch64-apple-darwin.tar.gz 81bf98a16d3d7230e4a9123fcede243d71ea31a577113476ed43f1cdf4773162 fd-v10.5.2-aarch64-apple-darwin/fd "$dir/fd"
        tool $jq-macos-arm64 2d75340ba57a4b4b4c8708a21c2dc8e958a48aaa8bba13b27f77f6e4c0eca07e jq "$dir/jq"
        ;;
    windows-x64)
        tool $rg-x86_64-pc-windows-msvc.zip f418ae83e63046a94a7b5f3a44bf3a169f66e689164856ecee02547131c73931 ripgrep-16.0.0-x86_64-pc-windows-msvc/rg.exe "$dir/rg.exe"
        tool $fd-x86_64-pc-windows-msvc.zip 7edac75ef96b7e9a01ebb251a21ee86ea365a09adcfb865f1ec3346a906153b6 fd-v10.5.2-x86_64-pc-windows-msvc/fd.exe "$dir/fd.exe"
        tool $jq-windows-amd64.exe a6fc67fedaf9128a3309a1e2ebb8b986aeccf70122ee46d2cb4849e423f0c627 jq.exe "$dir/jq.exe"
        ;;
    linux-x64-baseline)
        tool $rg-x86_64-unknown-linux-musl.tar.gz 54268ab4643c00a290a29b0086066d64b3f56236dd805ec64629a86f9bd29fd0 ripgrep-16.0.0-x86_64-unknown-linux-musl/rg "$dir/rg"
        tool $fd-x86_64-unknown-linux-musl.tar.gz 7e2d07fa2b8807642aaec67b7e2972a9fbe4db26fcb340a7372392db42b26694 fd-v10.5.2-x86_64-unknown-linux-musl/fd "$dir/fd"
        tool $jq-linux-amd64 b1c22172dd303f3be49e935aa56aa48a8b7a46e0bc838b4997d3bb451495870f jq "$dir/jq"
        ;;
    *)
        echo "usage: scripts/tools.sh <macos-arm64|windows-x64|linux-x64-baseline> <dir>" >&2
        exit 2
        ;;
esac

while read -r name version sums; do
    # shellcheck disable=SC2086
    blood_tool "$name" "$version" "$target" "$blood/bin/$name$exe" $sums
done <<'EOF'
bgrep 0.1.9 dee688d0274f37107aac96eafc5f37cba7df2dbac00aa06e11bc685c518c37d1 29273ae076bcbbf5a9d82dd2301fdd87c18a39e2429a71e727b3a8647c03f4d2 5978cab207bc2549862cc77b6cad35e3d65152338894b054bedbbc08f52f4802
bfd 0.1.5 f9a70153ac93bd2ad71ae68bff830117fbd78c62e0a64cb697902459f2bd5ac7 a36bdab3f23c37924e2676656173fbf808bdf711563c05f5d661b62cf7c2bdef f53ac8f69e20baee2298f77331cf1f13ba5caaffb278b3732c4d122155bfc7bb
bdu 0.1.3 6682382cf00cdbe4f873b40e0b258a0c89f85728498218e5222bca872b7f0594 1bb4dee9bfbbc614c108e00e27cd91604d83080bd59e43843efd8ba27c87f44a e1b8500c011cbfaca25ff459d195ca801cfaa009d7b6b797e8b0c8443389e38b
bjq 0.1.2 ea9528183c53e4bb60ba76dd9eb252dc458e75fdb2a05eee6ed27a3794bd94e1 559a699c14e4aacb837e26e6dbe8ec27abf2cd651be312726d58c1e13769fc32 20d6d71c8ceeabf250dbb4a508ef7efd6f6315ac42099fea71f4c82c1f0e35e8
bawk 0.1.3 d47811d41c48125616fde528cb0f9cc1172ab47b4be0c96d68512afa0ab580ec 2c3ac828a5708859ac55bb13d76f1b9a2498a42e4e0c0bb40f6e8471d4ec94ea 86f0f145f60b89e52e1d0966df0d0439e5c5c9cbc2c9e2ad56c6351d865d8b3e
EOF

# The shims are the same sh scripts on every system, so this one's blood-tools writes them.
case "$(uname -s)" in
    Darwin) host=macos-arm64 ;;
    Linux) host=linux-x64-baseline ;;
    *) host=windows-x64 ;;
esac
blood_tool blood-tools 0.2.1 $host "$cache/blood-tools" \
    c70f90fb4babcf4e23041797fcc5b76398ce48a55fea044169d2110606923854 \
    d4dafb212feb6634f96b22164aaf2bc4372cd9c16a1c1fc7134d4c59a1275322 \
    fd009d68242757cd120d7213484f249a23ee31af8e2cc70420726a57bb40f950
PATH="$blood/bin:$dir:$PATH" "$cache/blood-tools" shim --all --dir "$blood/shims" > /dev/null

if [ "$target" = "$host" ]; then
    for file in "$dir"/{rg,fd,jq}$exe "$blood"/bin/*; do "$file" --version > /dev/null; done
fi
