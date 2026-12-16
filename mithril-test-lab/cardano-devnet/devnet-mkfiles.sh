#!/usr/bin/env bash

set -e

# Debug mode
if [[ -n $DEBUG ]]; then
    set -x
fi

# Script directory variable (absolute path)
SCRIPT_DIRECTORY=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)

# Init script
. ${SCRIPT_DIRECTORY}/mkfiles/mkfiles-init.sh

# Generate the Cardano nodes topology
. ${SCRIPT_DIRECTORY}/mkfiles/mkfiles-topology-cardano.sh

# Generate Cardano devnet artifacts
. ${SCRIPT_DIRECTORY}/mkfiles/mkfiles-cardano.sh

# Generate the Leios artifacts (Leios mode only)
. ${SCRIPT_DIRECTORY}/mkfiles/mkfiles-leios.sh

# Generate the restored node artifacts
. ${SCRIPT_DIRECTORY}/mkfiles/mkfiles-restored-node.sh

# Generate the DMQ nodes topology
. ${SCRIPT_DIRECTORY}/mkfiles/mkfiles-topology-dmq.sh

# Generate Cardano DMQ artifacts
. ${SCRIPT_DIRECTORY}/mkfiles/mkfiles-dmq.sh

# Generate the start scripts
. ${SCRIPT_DIRECTORY}/mkfiles/mkfiles-start.sh

# Generate the pools scripts
. ${SCRIPT_DIRECTORY}/mkfiles/mkfiles-pools.sh

# Generate the Mithril delegation scripts
. ${SCRIPT_DIRECTORY}/mkfiles/mkfiles-mithril-delegation.sh

# Generate the Cardano chain lib file
. ${SCRIPT_DIRECTORY}/mkfiles/lib/mkfiles-cardano-chain.sh

# Generate the Mithril era scripts
. ${SCRIPT_DIRECTORY}/mkfiles/mkfiles-mithril-era.sh

# Generate the protocol configuration scripts
. ${SCRIPT_DIRECTORY}/mkfiles/mkfiles-protocol-configuration.sh

# Generate the Mithril payment scripts
. ${SCRIPT_DIRECTORY}/mkfiles/mkfiles-mithril-payment.sh

# Generate the query scripts
. ${SCRIPT_DIRECTORY}/mkfiles/mkfiles-query.sh

# Cleanup
. ${SCRIPT_DIRECTORY}/mkfiles/mkfiles-cleanup.sh

