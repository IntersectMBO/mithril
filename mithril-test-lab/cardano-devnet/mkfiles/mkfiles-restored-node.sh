# Restored node scripts: start and stop a full node on a database restored by the Mithril client
RESTORED_NODE=node-restored
RESTORED_NODE_PORT=$(( NODE_PORT + 1 ))
mkdir -p ${RESTORED_NODE}/ipc

cat >> start-restored-node.sh <<EOF
#!/usr/bin/env bash
# Start a Cardano full node on a database restored by the Mithril client, connected to the devnet pools, in the background.
# Usage: RESTORED_DB_PATH=<restored database directory> ./start-restored-node.sh
# Requires: the configuration and the topology of node-full1
set -e
if [ "\$1" = "--help" ]; then
  sed -n 2,4p "\$0"
  exit 0
fi
if [ -z "\${RESTORED_DB_PATH}" ]; then
  echo "Error: the 'RESTORED_DB_PATH' environment variable is required"
  exit 1
fi
if [ ! -d "\${RESTORED_DB_PATH}/immutable" ]; then
  echo "Error: no immutable files found in '\${RESTORED_DB_PATH}'"
  exit 1
fi
if [ -f ${RESTORED_NODE}/pid ] && kill -0 \$(cat ${RESTORED_NODE}/pid) 2> /dev/null; then
  echo "Error: the Cardano node '${RESTORED_NODE}' is already running, stop it with ./stop-restored-node.sh"
  exit 1
fi

echo ">> Start Cardano node '${RESTORED_NODE}' on the restored database '\${RESTORED_DB_PATH}'"
nohup $CARDANO_NODE run \\
  --config                          node-full1/configuration.yaml \\
  --topology                        node-full1/topology.json \\
  --database-path                   "\${RESTORED_DB_PATH}" \\
  --socket-path                     ${RESTORED_NODE}/ipc/node.sock \\
  --port                            ${RESTORED_NODE_PORT} \\
  > ${RESTORED_NODE}/node.log 2>&1 &
echo \$! > ${RESTORED_NODE}/pid
echo ">> Cardano node '${RESTORED_NODE}' started (log: ${RESTORED_NODE}/node.log)"
EOF
chmod u+x start-restored-node.sh

cat >> stop-restored-node.sh <<EOF
#!/usr/bin/env bash
# Stop the Cardano full node started on a restored database by start-restored-node.sh, and wait for its exit.
# Usage: ./stop-restored-node.sh
if [ "\$1" = "--help" ]; then
  sed -n 2,3p "\$0"
  exit 0
fi
if [ ! -f ${RESTORED_NODE}/pid ]; then
  echo ">> Cardano node '${RESTORED_NODE}' is not started"
  exit 0
fi

echo ">> Stop Cardano node '${RESTORED_NODE}'"
RESTORED_NODE_PID=\$(cat ${RESTORED_NODE}/pid)
kill \${RESTORED_NODE_PID} 2> /dev/null || true
while kill -0 \${RESTORED_NODE_PID} 2> /dev/null; do
  sleep 0.2
done
rm -f ${RESTORED_NODE}/pid ${RESTORED_NODE}/ipc/node.sock
echo ">> Cardano node '${RESTORED_NODE}' stopped"
EOF
chmod u+x stop-restored-node.sh
