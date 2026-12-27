cat >> start-cardano.sh <<EOF
#!/usr/bin/env bash

echo ">> Start Cardano network"
killall cardano-node > /dev/null 2>&1

# Stop when there's an error, activate it after the killall since it will report an error if it doesn't kill anything
set -e

$CARDANO_CLI --version
$CARDANO_NODE --version

EOF

for NODE in ${FULL_NODES}; do
  cat >> ${NODE}/start-node.sh <<EOF
#!/usr/bin/env bash

$CARDANO_NODE run \\
  --config                          ${NODE}/configuration.yaml \\
  --topology                        ${NODE}/topology.json \\
  --database-path                   ${NODE}/db \\
  --socket-path                     ${NODE}/ipc/node.sock \\
  --port                            $(cat ${NODE}/port) \\
  > ${NODE}/node.log
EOF
  chmod u+x ${NODE}/start-node.sh
  cat >> start-cardano.sh <<EOF
echo ">> Starting Cardano node '${NODE}'"
./${NODE}/start-node.sh &

EOF
done

# Only the first pool node starts and produces blocks at the system start: the nodes dial each other at the same
# instant and a failed dial is retried seconds later, while a pool node producing blocks that the other pool nodes
# do not sync forks beyond the security parameter within a second, and never joins their chain.
# The other pool nodes start once the first one listens, and produce blocks once all pool nodes sync each other.
FIRST_POOL_NODE=$(echo ${POOL_NODES} | cut -d ' ' -f 1)
NON_PRODUCING_POOL_NODES=$(echo ${POOL_NODES} | cut -s -d ' ' -f 2-)
POOL_NODES_PORTS=$(for NODE in ${POOL_NODES}; do cat ${NODE}/port; done | xargs)
for NODE in ${POOL_NODES}; do
  START_AS_NON_PRODUCING_NODE=""
  if [ "${NODE}" != "${FIRST_POOL_NODE}" ]; then
    START_AS_NON_PRODUCING_NODE="--start-as-non-producing-node"
  fi
  POOL_LEIOS_ARGS=""
  if [ "${USE_LEIOS}" = "true" ]; then
    POOL_LEIOS_ARGS="  --shelley-bls-key                 ${NODE}/shelley/bls.skey \\
"
  fi
  cat >> ${NODE}/start-node.sh <<EOF
#!/usr/bin/env bash

exec $CARDANO_NODE run \\
  --config                          ${NODE}/configuration.yaml \\
  --topology                        ${NODE}/topology.json \\
  --database-path                   ${NODE}/db \\
  --socket-path                     ${NODE}/ipc/node.sock \\
  --byron-delegation-certificate    ${NODE}/byron/delegate.cert \\
  --byron-signing-key               ${NODE}/byron/delegate.key \\
  --shelley-kes-key                 ${NODE}/shelley/kes.skey \\
  --shelley-vrf-key                 ${NODE}/shelley/vrf.skey \\
  --shelley-operational-certificate ${NODE}/shelley/opcert.cert \\
${POOL_LEIOS_ARGS}  --port                            $(cat ${NODE}/port) ${START_AS_NON_PRODUCING_NODE} \\
  > ${NODE}/node.log
EOF
  chmod u+x ${NODE}/start-node.sh
  if [ "${NODE}" == "${FIRST_POOL_NODE}" ]; then
    cat >> start-cardano.sh <<EOF
echo ">> Starting Cardano node '${NODE}'"
./${NODE}/start-node.sh &

EOF
  fi
done

cat >> start-cardano.sh <<EOF
echo ">> Wait for Cardano network to be ready"
CARDANO_ACTIVATION_WAIT_ROUNDS_MAX=300
CARDANO_ACTIVATION_WAIT_ROUNDS=1
CARDANO_ACTIVATION_WAIT_ROUND_DELAY=0.2
while true
do
    EPOCH=\$(CARDANO_NODE_SOCKET_PATH=node-pool1/ipc/node.sock $CARDANO_CLI $CARDANO_CLI_ERA query tip --testnet-magic ${NETWORK_MAGIC} 2> /dev/null | jq -r .epoch)
    if [ "\$EPOCH" != "" ] ; then
        echo ">>>> Cardano network is ready!"
        break
    else
        echo ">>>> Cardano network is not ready yet... [attempt \$CARDANO_ACTIVATION_WAIT_ROUNDS]"
        sleep \$CARDANO_ACTIVATION_WAIT_ROUND_DELAY
    fi
    CARDANO_ACTIVATION_WAIT_ROUNDS=\$(( \$CARDANO_ACTIVATION_WAIT_ROUNDS + 1 ))
    if [ "\$CARDANO_ACTIVATION_WAIT_ROUNDS" -gt "\$CARDANO_ACTIVATION_WAIT_ROUNDS_MAX" ] ; then
        echo ">>>> Timeout: Cardano network could no start within \$CARDANO_ACTIVATION_WAIT_ROUNDS_MAX attempts"
        exit 1
    fi
done

EOF

for NODE in ${NON_PRODUCING_POOL_NODES}; do
  cat >> start-cardano.sh <<EOF
echo ">> Starting Cardano node '${NODE}' without block production"
./${NODE}/start-node.sh &
echo \$! > ${NODE}/pid

EOF
done

cat >> start-cardano.sh <<EOF
echo ">> Enable the block production of the pool nodes once they all sync the chain of each other"
POOL_NODES_PORTS=(${POOL_NODES_PORTS})

# Tell if every pool node currently syncs the chain of every other pool node
function are_pool_nodes_syncing_each_other {
    for (( i=1; i<=${NUM_POOL_NODES}; i++ )); do
        for (( j=1; j<=${NUM_POOL_NODES}; j++ )); do
            if [ "\$i" != "\$j" ] && ! grep -s '"ns":"ChainSync.Client' node-pool\${i}/node.log | grep ":\${POOL_NODES_PORTS[j-1]}\"" | tail -n 1 | grep -q -v "ChainSync.Client.Termination"; then
                return 1
            fi
        done
    done
}

POOL_NODES_SYNC_WAIT_ROUNDS_MAX=30
POOL_NODES_SYNC_WAIT_ROUNDS=1
POOL_NODES_SYNC_WAIT_ROUND_DELAY=1
while true
do
    if are_pool_nodes_syncing_each_other ; then
        echo ">>>> Cardano pool nodes sync the chain of each other!"
        break
    else
        echo ">>>> Cardano pool nodes do not sync the chain of each other yet... [attempt \$POOL_NODES_SYNC_WAIT_ROUNDS]"
        sleep \$POOL_NODES_SYNC_WAIT_ROUND_DELAY
    fi
    POOL_NODES_SYNC_WAIT_ROUNDS=\$(( \$POOL_NODES_SYNC_WAIT_ROUNDS + 1 ))
    if [ "\$POOL_NODES_SYNC_WAIT_ROUNDS" -gt "\$POOL_NODES_SYNC_WAIT_ROUNDS_MAX" ] ; then
        echo ">>>> Timeout: Cardano pool nodes do not sync the chain of each other within \$POOL_NODES_SYNC_WAIT_ROUNDS_MAX attempts"
        exit 1
    fi
done
for NODE in ${NON_PRODUCING_POOL_NODES}; do
    echo ">>>> Enable the block production of '\${NODE}'"
    kill -HUP \$(cat \${NODE}/pid)
done

echo ">> Wait for Cardano nodes to have enough immutable files"
for NODE in ${ALL_NODES}; do
  echo ">> Wait for \${NODE} to have enough immutable files"
  NODE_ACTIVATION_WAIT_ROUNDS_MAX=100
  NODE_ACTIVATION_WAIT_ROUNDS=1
  NODE_ACTIVATION_WAIT_ROUND_DELAY=2
  while true
  do
      TOTAL_IMMUTABLE_FILES=\$(ls -1q \${NODE}/db/immutable | grep ".chunk" | wc -l)
      if [ "\$TOTAL_IMMUTABLE_FILES" -gt "1" ] ; then
          echo ">>>> \${NODE} has enough immutable files!"
          break
      else
          echo ">>>> \${NODE} has not enough immutable files yet... [attempt \$NODE_ACTIVATION_WAIT_ROUNDS]"
          sleep \$NODE_ACTIVATION_WAIT_ROUND_DELAY
      fi
      NODE_ACTIVATION_WAIT_ROUNDS=\$(( \$NODE_ACTIVATION_WAIT_ROUNDS + 1 ))
      if [ "\$NODE_ACTIVATION_WAIT_ROUNDS" -gt "\$NODE_ACTIVATION_WAIT_ROUNDS_MAX" ] ; then
          echo ">>>> Timeout: \${NODE} has not enough immutable files within \$NODE_ACTIVATION_WAIT_ROUNDS_MAX attempts"
          exit 1
      fi
  done
done

echo ">> Check that the Cardano pool nodes follow the same chain"
. ./cardano-chain.sh
exit_when_pool_nodes_are_partitioned

EOF

chmod u+x start-cardano.sh

cat >> start-dmq.sh <<EOF
#!/usr/bin/env bash

echo ">> Start DMQ network"
killall dmq-node > /dev/null 2>&1

# Stop when there's an error, activate it after the killall since it will report an error if it doesn't kill anything
set -e

$DMQ_NODE --version

EOF

# The signature spacing of the DMQ node is disabled ('--min-sig-delay 0s'): the expiration date of a
# signature is in seconds, and the devnet signers publish more than one signature per second
for NODE in ${ALL_NODES}; do
  cat >> ${NODE}/start-dmq.sh <<EOF
#!/usr/bin/env bash

$DMQ_NODE \\
  --configuration-file              ${NODE}/config.dmq.json \\
  --topology-file                   ${NODE}/topology.dmq.json \\
  --local-socket                    ${NODE}/ipc/dmq.node.sock \\
  --host-addr                       $(cat ${NODE}/host) \\
  --port                            $(cat ${NODE}/port.dmq) \\
  --min-sig-delay 0s \\
  > ${NODE}/dmq.node.log
EOF
  chmod u+x ${NODE}/start-dmq.sh
  cat >> start-dmq.sh <<EOF
echo ">> Starting DMQ node '${NODE}'"
./${NODE}/start-dmq.sh &

EOF
done

chmod u+x start-dmq.sh

STOP_LEIOS_LOAD=""
if [ "${USE_LEIOS}" = "true" ]; then
  STOP_LEIOS_LOAD=$'\necho ">> Stop transaction load"\nif [ -f tx-leios-load-supervisor.pid ]; then kill $(cat tx-leios-load-supervisor.pid) 2> /dev/null || true; rm -f tx-leios-load-supervisor.pid; fi\nkillall -q tx-firehose || true\n'
fi
cat >> stop.sh <<EOF
#!/usr/bin/env bash

echo ">> Stop Cardano network"
killall cardano-node

echo ">> Stop DMQ network"
killall -q dmq-node || true
${STOP_LEIOS_LOAD}
EOF
chmod u+x stop.sh
