ARTIFACTS_DIR_TEMP=./temp
mkdir -p ${ARTIFACTS_DIR_TEMP}

# Step 1: Bootstrap the devnet artifacts
# Adapted from https://github.com/IntersectMBO/cardano-node/blob/master/scripts/babbage/mkfiles.sh

UNAME=$(uname -s) SED=
case $UNAME in
  Darwin )      SED="gsed";;
  Linux )       SED="sed";;
esac


UNAME=$(uname -s) DATE=
case $UNAME in
  Darwin )      DATE="gdate";;
  Linux )       DATE="date";;
  MINGW64_NT* ) UNAME="Windows_NT"
                DATE="date";;
esac

CARDANO_BIN_PATH=./bin
CARDANO_CLI=${CARDANO_BIN_PATH}/cardano-cli
CARDANO_NODE=${CARDANO_BIN_PATH}/cardano-node
DMQ_NODE=${CARDANO_BIN_PATH}/dmq-node
NUM_SPO_NODES=$NUM_POOL_NODES
INIT_SUPPLY=12000000
TOTAL_SUPPLY=2000000000000
DELEGATED_SUPPLY=240000000002
SECURITY_PARAM=10
NUM_UTXO_KEYS=${NUM_SPO_NODES}
if [ "${USE_LEIOS}" = "true" ]; then
  # One more genesis UTxO key for the transaction load of the Leios mode
  NUM_UTXO_KEYS=$(( NUM_SPO_NODES + 1 ))
fi
START_GENESIS_DELAY=5

START_TIME="$(${DATE} -d "now + ${START_GENESIS_DELAY} seconds" +%s)"

cat > "${ARTIFACTS_DIR_TEMP}/byron.genesis.spec.json" <<EOF
{
  "heavyDelThd":     "300000000000",
  "maxBlockSize":    "2000000",
  "maxTxSize":       "4096",
  "maxHeaderSize":   "2000000",
  "maxProposalSize": "700",
  "mpcThd": "20000000000000",
  "scriptVersion": 0,
  "slotDuration": "1000",
  "softforkRule": {
    "initThd": "900000000000000",
    "minThd": "600000000000000",
    "thdDecrement": "50000000000000"
  },
  "txFeePolicy": {
    "multiplier": "43946000000",
    "summand": "155381000000000"
  },
  "unlockStakeEpoch": "18446744073709551615",
  "updateImplicit": "10000",
  "updateProposalThd": "100000000000000",
  "updateVoteThd": "1000000000000"
}
EOF

$CARDANO_CLI byron genesis genesis \
  --protocol-magic ${NETWORK_MAGIC} \
  --start-time "${START_TIME}" \
  --k ${SECURITY_PARAM} \
  --n-poor-addresses 0 \
  --n-delegate-addresses ${NUM_SPO_NODES} \
  --total-balance ${INIT_SUPPLY} \
  --delegate-share 1 \
  --avvm-entry-count 0 \
  --avvm-entry-balance 0 \
  --protocol-parameters-file "${ARTIFACTS_DIR_TEMP}/byron.genesis.spec.json" \
  --genesis-output-dir "${ARTIFACTS_DIR_TEMP}/byron-gen-command"

if [ "$(version_lt ${CARDANO_NODE_VERSION_RELEASE} 10.6.0)" = "true" ]; then
  GENESIS_ALONZO_FILE="8.12/alonzo-test-genesis.json"
  GENESIS_CONWAY_FILE="8.12/conway-test-genesis.json"
else
  GENESIS_ALONZO_FILE="10.6/alonzo-test-genesis.json"
  GENESIS_CONWAY_FILE="10.6/conway-test-genesis.json"
fi
cp $SCRIPT_DIRECTORY/configuration/$GENESIS_ALONZO_FILE "${ARTIFACTS_DIR_TEMP}/genesis.alonzo.spec.json"
cp $SCRIPT_DIRECTORY/configuration/$GENESIS_CONWAY_FILE "${ARTIFACTS_DIR_TEMP}/genesis.conway.spec.json"

cp $SCRIPT_DIRECTORY/configuration/configuration.yaml "${ARTIFACTS_DIR_TEMP}/"
$SED -i "${ARTIFACTS_DIR_TEMP}/configuration.yaml" \
     -e 's/Protocol: RealPBFT/Protocol: Cardano/' \
     -e '/^Protocol:/ aPBftSignatureThreshold: 0.6' \
     -e 's/minSeverity: Info/minSeverity: Info/' \
     -e 's/: True/: False/' \
     -e 's/TracingVerbosity: NormalVerbosity/TracingVerbosity: NormalVerbosity/' \
     -e 's/TurnOnLogging: False/TurnOnLogging: True/' \
     -e 's/TraceChainDb: False/TraceChainDb: True/' \
     -e 's/TraceErrorPolicy: False/TraceErrorPolicy: True/' \
     -e 's/TraceLocalErrorPolicy: False/TraceLocalErrorPolicy: True/' \
     -e 's/TraceMempool: False/TraceMempool: True/' \
     -e 's|GenesisFile: genesis.json|ByronGenesisFile: byron/genesis.json|' \
     -e '/ByronGenesisFile/ aShelleyGenesisFile: shelley/genesis.json' \
     -e '/ByronGenesisFile/ aAlonzoGenesisFile: shelley/genesis.alonzo.json' \
     -e '/ByronGenesisFile/ aConwayGenesisFile: shelley/genesis.conway.json' \
     -e 's/RequiresNoMagic/RequiresMagic/' \
     -e 's/LastKnownBlockVersion-Major: 0/LastKnownBlockVersion-Major: 6/' \
     -e 's/LastKnownBlockVersion-Minor: 2/LastKnownBlockVersion-Minor: 0/'

echo "TestShelleyHardForkAtEpoch: 0" >> "${ARTIFACTS_DIR_TEMP}/configuration.yaml"
echo "TestAllegraHardForkAtEpoch: 0" >> "${ARTIFACTS_DIR_TEMP}/configuration.yaml"
echo "TestMaryHardForkAtEpoch: 0" >> "${ARTIFACTS_DIR_TEMP}/configuration.yaml"
echo "TestAlonzoHardForkAtEpoch: 0" >> "${ARTIFACTS_DIR_TEMP}/configuration.yaml"
echo "TestBabbageHardForkAtEpoch: 0" >> "${ARTIFACTS_DIR_TEMP}/configuration.yaml"
echo "TestConwayHardForkAtEpoch: 0" >> "${ARTIFACTS_DIR_TEMP}/configuration.yaml"
if [ "${CARDANO_LATEST_ERA}" = "dijkstra" ]; then
  echo "TestDijkstraHardForkAtEpoch: ${CARDANO_HARD_FORK_LATEST_ERA_AT_EPOCH}" >> "${ARTIFACTS_DIR_TEMP}/configuration.yaml"
  echo "ExperimentalHardForksEnabled: True" >> "${ARTIFACTS_DIR_TEMP}/configuration.yaml"
  echo "DijkstraGenesisFile: shelley/genesis.dijkstra.json" >> "${ARTIFACTS_DIR_TEMP}/configuration.yaml"
fi
echo "ExperimentalProtocolsEnabled: True" >> "${ARTIFACTS_DIR_TEMP}/configuration.yaml"

# Tune the UTxO-HD ledger state snapshot policy for cardano-node 11.1.0+ so the aggregator can build the Cardano database artifact
if [ "$(version_lt ${CARDANO_NODE_VERSION_RELEASE} 11.1.0)" = "false" ]; then
  # Take a snapshot once every epoch (epoch length * slot length), but never faster than once per second
  SNAPSHOT_INTERVAL=$(awk "BEGIN { interval = ${EPOCH_LENGTH} * ${SLOT_LENGTH}; if (interval < 1) interval = 1; printf \"%d\", interval }")
  cat >> "${ARTIFACTS_DIR_TEMP}/configuration.yaml" <<EOF
LedgerDB:
  Backend: V2InMemory
  SnapshotInterval: ${SNAPSHOT_INTERVAL}
  SlotOffset: 0
  RateLimit: 0
  MinDelay: 0
  MaxDelay: 0
EOF
fi

$CARDANO_CLI $CARDANO_CLI_ERA genesis create-staked --genesis-dir "${ARTIFACTS_DIR_TEMP}" \
  --testnet-magic "${NETWORK_MAGIC}" \
  --gen-pools ${NUM_SPO_NODES} \
  --supply ${TOTAL_SUPPLY} \
  --supply-delegated ${DELEGATED_SUPPLY} \
  --gen-stake-delegs ${NUM_SPO_NODES} \
  --gen-utxo-keys ${NUM_UTXO_KEYS}

## Customize the Shelley genesis file
if [ "${CARDANO_LATEST_ERA}" = "dijkstra" ]; then
  PROTOCOL_VERSION_MAJOR=12
else
  PROTOCOL_VERSION_MAJOR=10
fi
cat ${ARTIFACTS_DIR_TEMP}/genesis.json | jq --argjson slot_length ${SLOT_LENGTH} --argjson epoch_length ${EPOCH_LENGTH} --argjson active_slots_coeff ${ACTIVE_SLOTS_COEFF} --argjson security_param ${SECURITY_PARAM} '. + {slotLength: $slot_length, activeSlotsCoeff: $active_slots_coeff, securityParam: $security_param, epochLength: $epoch_length, maxLovelaceSupply: 10000000000000, updateQuorum: 2}' > ${ARTIFACTS_DIR_TEMP}/genesis.json.tmp
cat ${ARTIFACTS_DIR_TEMP}/genesis.json.tmp | jq --raw-output --argjson protocol_version_major ${PROTOCOL_VERSION_MAJOR} '.protocolParams.protocolVersion.major = $protocol_version_major | .protocolParams.minFeeA = 44 | .protocolParams.minFeeB = 155381 | .protocolParams.minUTxOValue = 1000000 | .protocolParams.decentralisationParam = 0.7 | .protocolParams.rho = 0.1 | .protocolParams.tau = 0.1'  > ${ARTIFACTS_DIR_TEMP}/genesis.json
rm ${ARTIFACTS_DIR_TEMP}/genesis.json.tmp

## Add the Dijkstra genesis file, the latest era from cardano-node 11.3.0
if [ "${CARDANO_LATEST_ERA}" = "dijkstra" ]; then
  cp $SCRIPT_DIRECTORY/configuration/11.3/dijkstra-test-genesis.json "${ARTIFACTS_DIR_TEMP}/genesis.dijkstra.json"
fi

# cardano-cli 11.1.0+ moves the initial funds, stake pools and stake delegations into an 'extraConfig' block the node fails to parse; migrate them back into the top-level fields the node expects, then remove the block
if [ "$(version_lt ${CARDANO_NODE_VERSION_RELEASE} 11.1.0)" = "false" ]; then
  cat ${ARTIFACTS_DIR_TEMP}/genesis.json | jq '
    .initialFunds = .extraConfig.initialFunds.data
    | .staking.stake = .extraConfig.stakeCredentials.data
    | .staking.pools = (.extraConfig.stakePools.data | with_entries(.value = {
        publicKey: .value.poolId,
        vrf: .value.vrf,
        pledge: .value.pledge,
        cost: .value.cost,
        margin: .value.margin,
        rewardAccount: .value.accountAddress,
        owners: .value.owners,
        relays: .value.relays,
        metadata: .value.metadata
      }))
    | del(.extraConfig)
  ' > ${ARTIFACTS_DIR_TEMP}/genesis.json.tmp
  mv ${ARTIFACTS_DIR_TEMP}/genesis.json.tmp ${ARTIFACTS_DIR_TEMP}/genesis.json
fi

## Give the pools BLS keys and tune the genesis files for the Leios mode
if [ "${USE_LEIOS}" = "true" ]; then
  . ${SCRIPT_DIRECTORY}/mkfiles/lib/mkfiles-leios-genesis.sh
fi

# Create configuration file for the snapshot converter, the genesis hashes are mandatory since cardano-node 11.2.0
cat > "${ARTIFACTS_DIR_TEMP}/snapshot-converter-config.json" <<EOF
{
    "AlonzoGenesisFile": "shelley/genesis.alonzo.json",
    "AlonzoGenesisHash": "$($CARDANO_CLI hash genesis-file --genesis ${ARTIFACTS_DIR_TEMP}/genesis.alonzo.json)",
    "ByronGenesisFile": "byron/genesis.json",
    "ByronGenesisHash": "$($CARDANO_CLI byron genesis print-genesis-hash --genesis-json ${ARTIFACTS_DIR_TEMP}/byron-gen-command/genesis.json)",
    "ConwayGenesisFile": "shelley/genesis.conway.json",
    "ConwayGenesisHash": "$($CARDANO_CLI hash genesis-file --genesis ${ARTIFACTS_DIR_TEMP}/genesis.conway.json)",
    "ShelleyGenesisFile": "shelley/genesis.json",
    "ShelleyGenesisHash": "$($CARDANO_CLI hash genesis-file --genesis ${ARTIFACTS_DIR_TEMP}/genesis.json)",
    "RequiresNetworkMagic": "RequiresMagic"
}
EOF
if [ "${CARDANO_LATEST_ERA}" = "dijkstra" ]; then
  cat ${ARTIFACTS_DIR_TEMP}/snapshot-converter-config.json | jq --arg dijkstra_genesis_hash "$($CARDANO_CLI hash genesis-file --genesis ${ARTIFACTS_DIR_TEMP}/genesis.dijkstra.json)" '. + {DijkstraGenesisFile: "shelley/genesis.dijkstra.json", DijkstraGenesisHash: $dijkstra_genesis_hash, ExperimentalHardForksEnabled: true}' > ${ARTIFACTS_DIR_TEMP}/snapshot-converter-config.json.tmp
  mv ${ARTIFACTS_DIR_TEMP}/snapshot-converter-config.json.tmp ${ARTIFACTS_DIR_TEMP}/snapshot-converter-config.json
fi

# Add the Dijkstra genesis file, mandatory since cardano-node 12.0.0 even without a hard fork to Dijkstra
if [ "$(version_lt ${CARDANO_NODE_VERSION_RELEASE} 12.0.0)" = "false" ]; then
  cp $SCRIPT_DIRECTORY/configuration/12.0/dijkstra-test-genesis.json "${ARTIFACTS_DIR_TEMP}/genesis.dijkstra.json"
  echo "DijkstraGenesisFile: shelley/genesis.dijkstra.json" >> "${ARTIFACTS_DIR_TEMP}/configuration.yaml"
  cat ${ARTIFACTS_DIR_TEMP}/snapshot-converter-config.json | jq --arg dijkstra_genesis_hash "$($CARDANO_CLI hash genesis-file --genesis ${ARTIFACTS_DIR_TEMP}/genesis.dijkstra.json)" '. + {DijkstraGenesisFile: "shelley/genesis.dijkstra.json", DijkstraGenesisHash: $dijkstra_genesis_hash}' > ${ARTIFACTS_DIR_TEMP}/snapshot-converter-config.json.tmp
  mv ${ARTIFACTS_DIR_TEMP}/snapshot-converter-config.json.tmp ${ARTIFACTS_DIR_TEMP}/snapshot-converter-config.json
fi

# Step 2: Dispatch artifacts in the correct directories

## Copy the configuration files
for NODE in ${ALL_NODES}; do
  cp ${ARTIFACTS_DIR_TEMP}/configuration.yaml ${NODE}/
  cp ${ARTIFACTS_DIR_TEMP}/snapshot-converter-config.json ${NODE}/
done

## Copy the Byron genesis files
for NODE in ${ALL_NODES}; do
  cp ${ARTIFACTS_DIR_TEMP}/byron-gen-command/genesis.json ${NODE}/byron/
  cp ${ARTIFACTS_DIR_TEMP}/genesis.spec.json ${NODE}/byron/
done

## Copy the Byron delegation artifacts
for N in ${POOL_NODES_N}; do
  cp ${ARTIFACTS_DIR_TEMP}/byron-gen-command/delegate-keys.00$((${N} - 1)).key node-pool${N}/byron/delegate.key
  cp ${ARTIFACTS_DIR_TEMP}/byron-gen-command/delegation-cert.00$((${N} - 1)).json node-pool${N}/byron/delegate.cert
done

## Copy the Shelley genesis files
for NODE in ${ALL_NODES}; do
  cp ${ARTIFACTS_DIR_TEMP}/genesis*.json ${NODE}/shelley/
done

## Copy the SPO artifacts
for N in ${POOL_NODES_N}; do
  cp ${ARTIFACTS_DIR_TEMP}/pools/vrf${N}.skey node-pool${N}/shelley/vrf.skey
  cp ${ARTIFACTS_DIR_TEMP}/pools/vrf${N}.vkey node-pool${N}/shelley/vrf.vkey
  cp ${ARTIFACTS_DIR_TEMP}/pools/cold${N}.skey node-pool${N}/shelley/cold.skey
  cp ${ARTIFACTS_DIR_TEMP}/pools/cold${N}.vkey node-pool${N}/shelley/cold.vkey
  cp ${ARTIFACTS_DIR_TEMP}/pools/kes${N}.skey node-pool${N}/shelley/kes.skey
  cp ${ARTIFACTS_DIR_TEMP}/pools/kes${N}.vkey node-pool${N}/shelley/kes.vkey
  cp ${ARTIFACTS_DIR_TEMP}/pools/opcert${N}.counter node-pool${N}/shelley/opcert.counter  
  cp ${ARTIFACTS_DIR_TEMP}/pools/opcert${N}.cert node-pool${N}/shelley/opcert.cert  
  if [ "${USE_LEIOS}" = "true" ]; then
    cp ${ARTIFACTS_DIR_TEMP}/pools/bls${N}.skey node-pool${N}/shelley/bls.skey
    cp ${ARTIFACTS_DIR_TEMP}/pools/bls${N}.vkey node-pool${N}/shelley/bls.vkey
  fi
done

# Prepare staking
cp -r ${ARTIFACTS_DIR_TEMP}/utxo-keys/* addresses

for ADDR in ${UTXO_ADDRS}; do
    # Payment addresses
    $CARDANO_CLI $CARDANO_CLI_ERA address build \
        --payment-verification-key-file addresses/${ADDR}.vkey \
        --testnet-magic ${NETWORK_MAGIC} \
        --out-file addresses/${ADDR}.addr
done

for ADDR in ${USER_ADDRS}; do
  # Payment address keys
  $CARDANO_CLI $CARDANO_CLI_ERA address key-gen \
      --verification-key-file addresses/${ADDR}.vkey \
      --signing-key-file      addresses/${ADDR}.skey

  # Stake address keys
  $CARDANO_CLI $CARDANO_CLI_ERA stake-address key-gen \
      --verification-key-file addresses/${ADDR}-stake.vkey \
      --signing-key-file      addresses/${ADDR}-stake.skey

  # Payment addresses
  $CARDANO_CLI $CARDANO_CLI_ERA address build \
      --payment-verification-key-file addresses/${ADDR}.vkey \
      --stake-verification-key-file addresses/${ADDR}-stake.vkey \
      --testnet-magic ${NETWORK_MAGIC} \
      --out-file addresses/${ADDR}.addr

  # Stake addresses
  $CARDANO_CLI $CARDANO_CLI_ERA stake-address build \
      --stake-verification-key-file addresses/${ADDR}-stake.vkey \
      --testnet-magic ${NETWORK_MAGIC} \
      --out-file addresses/${ADDR}-stake.addr
  
done

