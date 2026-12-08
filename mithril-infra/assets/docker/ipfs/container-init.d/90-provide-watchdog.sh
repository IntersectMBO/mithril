#!/bin/sh

# TEMPORARY workaround for #3728, remove once Kubo ships a go-libp2p-kad-dht fix: a DHT stream write
# without deadline can block provide workers indefinitely. Shuts the node down, to be restarted, when
# at least 2 periodic provide workers have stayed busy for 6 hours, which does not happen on a healthy
# node where a region reprovide takes a few minutes, unless archives are being uploaded to or pinned by
# the node.

# Runs an ipfs command against the node, authenticated when the RPC API requires a token
ipfs_cli() {
  ipfs --timeout=60s ${IPFS_RPC_AUTH_TOKEN:+--api-auth "bearer:${IPFS_RPC_AUTH_TOKEN}"} "$@"
}

# Succeeds when one of the RPC commands used to upload or pin the archives is running
uploading() {
  ipfs_cli diag cmds 2>/dev/null \
    | awk '$2 == "true" && ($1 == "add" || $1 ~ /^files\// || $1 ~ /^pin\// || $1 == "name/publish") { found = 1 } END { exit !found }'
}

# The check loop runs in the background so that the node start is not blocked, and it stops with the
# node (Docker container or systemd service)
(
  busy_checks=0
  # Every 15 minutes, count the consecutive checks with at least 2 active periodic provide workers
  while sleep 900; do
    active=$(ipfs_cli provide stat --all 2>/dev/null | awk '$1 == "Active:" { print $2; exit }')
    # A failed check keeps the count of the previous ones
    case "$active" in '' | *[!0-9]*) continue ;; esac
    if [ "$active" -ge 2 ]; then busy_checks=$((busy_checks + 1)); else busy_checks=0; fi
    # 24 consecutive checks cover 6 hours, the busy workers are reported every hour until then
    if [ "$busy_checks" -lt 24 ]; then
      if [ "$busy_checks" -gt 0 ] && [ $((busy_checks % 4)) -eq 0 ]; then
        echo "provide-watchdog: ${active} periodic provide workers busy for $((busy_checks / 4)) hour(s), restart after 6 hours"
      fi
      continue
    fi
    # Check twice to avoid shutting down in the short gap between two RPC calls of the same upload,
    # a postponed restart is attempted again at the next check
    if uploading || { sleep 30; uploading; }; then
      echo "provide-watchdog: ${active} periodic provide workers busy for 6 hours, restart postponed as an upload or a pin is running"
      continue
    fi
    echo "provide-watchdog: ${active} periodic provide workers busy for 6 hours, shutting down the node to restart it"
    # The daemon exits and is started again by the restart policy of its Docker container or systemd service
    ipfs_cli shutdown
  done
) &
