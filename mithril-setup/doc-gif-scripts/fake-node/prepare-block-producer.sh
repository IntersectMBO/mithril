#!/usr/bin/env bash
# Prepares a fake Cardano block producer for the recordings of `mithril-setup signer`.
# With --without-node, the machine is prepared but no Cardano node runs.
# Meant to run in the VHS Docker container only: it creates the `cardano` user
# and writes to `/cardano` and `/opt/cardano`.
set -euo pipefail

FAKE_NODE_DIR="$(dirname "$(readlink -f "$0")")"
WITHOUT_NODE="${1:-}"

useradd --create-home --shell /bin/bash cardano 2>/dev/null || true
mkdir -p /cardano/config /cardano/db /cardano/ipc /cardano/keys /opt/cardano/bin
cp "$FAKE_NODE_DIR"/config/*.json /cardano/config/
# The fake Cardano node is a copy of bash that only waits: it runs as `cardano-node`,
# so that `mithril-setup` discovers its command line, which bash ignores after the script
cp "$(command -v bash)" /opt/cardano/bin/cardano-node
echo '{"type": "KesSigningKey_ed25519_kes_2^6", "cborHex": "..."}' > /cardano/keys/kes.skey
echo '{"type": "VrfSigningKey_PraosVRF", "cborHex": "..."}' > /cardano/keys/vrf.skey
echo '{"type": "NodeOperationalCertificate", "cborHex": "..."}' > /cardano/keys/node.cert
touch /cardano/ipc/node.socket
chown -R cardano:cardano /cardano
cp /mithril-setup/mithril-setup /home/cardano/mithril-setup
chown cardano:cardano /home/cardano/mithril-setup

[[ "$WITHOUT_NODE" == '--without-node' ]] && exit 0

su cardano -c 'nohup /opt/cardano/bin/cardano-node -c "while :; do sleep 3600; done" cardano-node run \
  --config /cardano/config/config.json \
  --topology /cardano/config/topology.json \
  --database-path /cardano/db \
  --socket-path /cardano/ipc/node.socket \
  --host-addr 192.168.1.60 \
  --port 3001 \
  --shelley-kes-key /cardano/keys/kes.skey \
  --shelley-vrf-key /cardano/keys/vrf.skey \
  --shelley-operational-certificate /cardano/keys/node.cert \
  >/dev/null 2>&1 &'
