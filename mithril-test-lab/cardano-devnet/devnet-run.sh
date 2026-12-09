#!/usr/bin/env bash
set -e

# Default values
if [ -z "${NODES}" ]; then 
  NODES="*"
fi
if [ -z "${ARTIFACTS_DIR}" ]; then 
  ARTIFACTS_DIR="artifacts"
fi
if [ -z "${FORCE_DELETE_ARTIFACTS_DIR}" ]; then 
  FORCE_DELETE_ARTIFACTS_DIR="true"
fi
if [ -z "${DELEGATE_PERIOD}" ]; then 
  DELEGATE_PERIOD="180"
fi


# Bootstrap devnet
echo "====================================================================="
echo " Bootstrap Cardano devnet"
echo "====================================================================="
echo
if [[ "$FORCE_DELETE_ARTIFACTS_DIR" == "true" ]]; then
  echo ">> The ${ARTIFACTS_DIR} directory was force deleted"
  rm -rf ${ARTIFACTS_DIR} > /dev/null
fi
ARTIFACTS_DIR=${ARTIFACTS_DIR} $(pwd)/devnet-mkfiles.sh
echo

# Change directory
pushd ${ARTIFACTS_DIR} > /dev/null

# Start devnet Cardano nodes
echo "====================================================================="
echo " Start Cardano nodes"
echo "====================================================================="
echo
./start-cardano.sh
echo

# Start devnet DMQ nodes
if [[ "${NODES}" = *"dmq"* ]] || [[ "${NODES}" = "*" ]]; then
    echo "====================================================================="
    echo " Start DMQ nodes"
    echo "====================================================================="
    echo
    ./start-dmq.sh
    echo
fi

# Start the transaction load of the Leios mode
if [[ "${USE_LEIOS}" == "true" ]]; then
    echo "====================================================================="
    echo " Start Leios transaction load"
    echo "====================================================================="
    echo
    ./load-mithril.sh
    echo
fi

# Schedule stake delegation
echo "====================================================================="
echo " Schedule Cardano Stake Delegation"
echo "====================================================================="
echo
DELEGATION_ROUND=0
echo ">> Begin scheduled stakes delegation"
while true
do
    echo ">> $(date +"%T"): Wait ${DELEGATE_PERIOD}s until next stakes delegation round..."
    sleep ${DELEGATE_PERIOD}
    DELEGATION_ROUND=$(( $DELEGATION_ROUND + 1 ))
    echo ">> Run stakes delegation round #${DELEGATION_ROUND}!"
    DELEGATION_ROUND=${DELEGATION_ROUND} ./delegate.sh
    if [[ "${USE_LEIOS}" == "true" ]]; then
        echo ">> Restart the Leios transaction load"
        ./load-mithril.sh
    fi
done
echo


popd