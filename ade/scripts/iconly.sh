#!/bin/sh
# Checks out the private rokartur/icons submodule (assets/iconly) with the read-only deploy key in $ICONS_DEPLOY_KEY.
set -eu
: "${ICONS_DEPLOY_KEY:?is not set}"
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
printf '%s\n' "$ICONS_DEPLOY_KEY" > "$dir/key"
chmod 600 "$dir/key"
# GitHub's published ed25519 host key, so the clone cannot be pointed at another host.
echo 'github.com ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl' > "$dir/known_hosts"
cd "$(dirname "$0")/.."
git -c url."git@github.com:".insteadOf=https://github.com/ \
  -c core.sshCommand="ssh -i $dir/key -o IdentitiesOnly=yes -o UserKnownHostsFile=$dir/known_hosts" \
  submodule update --init assets/iconly
