# Sourced by the scripts here. A connection to the Studio that died is noticed after a minute: without this its command
# waits for ever, and with it the whole queue. offload is a bash script too, so it takes the function along.
ssh() { command ssh -o ConnectTimeout=60 -o ServerAliveInterval=15 -o ServerAliveCountMax=4 "$@"; }
export -f ssh
export RSYNC_RSH="ssh -o ConnectTimeout=60 -o ServerAliveInterval=15 -o ServerAliveCountMax=4"
