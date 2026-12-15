#!/bin/bash

# Sets up an IPFS replica of the Mithril immutable archives.
#
# The script installs a Kubo node (binary with a systemd service, or Docker container), then a systemd
# service and timer that resolve the IPNS name of the archives every 30 minutes and pin each new
# version of the directory, keeping the previous versions pinned.

set -euo pipefail

DEPLOYMENT=${DEPLOYMENT:-binary}
KUBO_VERSION=${KUBO_VERSION:-v0.43.2}
PUBLIC_IP_ADDRESS=${PUBLIC_IP_ADDRESS:-}
IPNS_NAME=${IPNS_NAME:-}
PROVIDE_WATCHDOG=${PROVIDE_WATCHDOG:-true}
CONTAINER_NAME=mithril-ipfs
INSTALL_DIR=/opt/mithril-ipfs
REPOSITORY_DIR=/var/lib/mithril-ipfs
REPLICATION_SCRIPT=$INSTALL_DIR/replicate-immutable-archives.sh
BINARY_PROVIDE_WATCHDOG_SCRIPT=$INSTALL_DIR/provide-watchdog.sh
DOCKER_PROVIDE_WATCHDOG_SCRIPT=$INSTALL_DIR/container-init.d/90-provide-watchdog.sh
NODE_SETTINGS=(
    "Internal.Bitswap.TaskWorkerCount 128"
    "Internal.Bitswap.EngineTaskWorkerCount 128"
    "Internal.Bitswap.EngineBlockstoreWorkerCount 256"
    "Internal.Bitswap.MaxOutstandingBytesPerPeer 8388608"
    "Swarm.ConnMgr.LowWater 200"
    "Swarm.ConnMgr.HighWater 800"
    "Provide.DHT.MaxWorkers 24"
    "Provide.DHT.DedicatedPeriodicWorkers 4"
    "Provide.DHT.MaxProvideConnsPerWorker 30"
)
# A stuck DHT provide worker blocks the daemon shutdown up to the default 12 hours: force the
# exit after 2 minutes so that the node is restarted, a healthy shutdown takes a few seconds
SHUTDOWN_TIMEOUT=2m

print_help() {
    cat << EOF
Sets up an IPFS replica of the Mithril immutable archives (Kubo node, replication service and timer).

Usage:
  IPNS_NAME=<name> [OPTIONAL_VARIABLES] bash setup_ipfs_replica.sh

Required variables:
  IPNS_NAME          IPNS name of the immutable archives (eg, /ipns/immutables.testing-preview.api.mithril.network)

Optional variables:
  DEPLOYMENT         'binary' (default) or 'docker'
  PUBLIC_IP_ADDRESS  Public IPv4 or IPv6 address announced by the node, if it is behind a NAT
  KUBO_VERSION       Kubo version to install (default: v0.43.2)
  PROVIDE_WATCHDOG   'false' to not restart the node when its DHT provide workers stay stuck (default: true)

Options:
  -h, --help         Print this help
EOF
}

fail() {
    echo ">> ERROR: $1" >&2
    exit 1
}

check_commands() {
    local command_name
    for command_name in "$@"; do
        command -v "$command_name" > /dev/null || fail "The '$command_name' command is required but not installed."
    done
}

check_dependencies() {
    check_commands sudo systemctl
    sudo -v || fail "The current user must have sudo rights."
    if [ "$DEPLOYMENT" = "binary" ]; then
        check_commands curl tar sha512sum mktemp uname useradd install
    else
        check_commands docker
        docker info > /dev/null 2>&1 || fail "The Docker daemon is not reachable by the current user (eg, add it to the 'docker' group)."
    fi
}

check_variables() {
    [ -n "$IPNS_NAME" ] || fail "Required environment variable IPNS_NAME is not set (see --help)."
    [[ "$IPNS_NAME" =~ ^/ipns/[A-Za-z0-9.-]+$ ]] || fail "IPNS_NAME must look like '/ipns/<name>', got '$IPNS_NAME'."
    [[ "$KUBO_VERSION" =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-rc[0-9]+)?$ ]] || fail "KUBO_VERSION must look like 'v0.43.2', got '$KUBO_VERSION'."
    [ "$DEPLOYMENT" = "binary" ] || [ "$DEPLOYMENT" = "docker" ] || fail "DEPLOYMENT must be 'binary' or 'docker', got '$DEPLOYMENT'."
    [ "$PROVIDE_WATCHDOG" = "true" ] || [ "$PROVIDE_WATCHDOG" = "false" ] || fail "PROVIDE_WATCHDOG must be 'true' or 'false', got '$PROVIDE_WATCHDOG'."
}

announced_addresses() {
    local protocol
    if [[ "$PUBLIC_IP_ADDRESS" =~ ^([0-9]{1,3}\.){3}[0-9]{1,3}$ ]]; then
        protocol=ip4
    elif [[ "$PUBLIC_IP_ADDRESS" =~ ^[0-9A-Fa-f:]+$ ]] && [[ "$PUBLIC_IP_ADDRESS" == *:* ]]; then
        protocol=ip6
    else
        fail "PUBLIC_IP_ADDRESS must be an IPv4 or IPv6 address, got '$PUBLIC_IP_ADDRESS'."
    fi
    echo "[\"/$protocol/$PUBLIC_IP_ADDRESS/tcp/4001\", \"/$protocol/$PUBLIC_IP_ADDRESS/udp/4001/quic-v1\"]"
}

write_replication_script() {
    echo ">> Writing the replication script $REPLICATION_SCRIPT"
    sudo mkdir -p "$INSTALL_DIR"
    sudo tee "$REPLICATION_SCRIPT" > /dev/null << "EOF"
#!/bin/sh

# Pins the latest version of the immutable archives directory published under an IPNS name,
# keeping the previous versions pinned as older snapshots still reference them.

set -eu

ipns_name="$1"
state_file="${IPFS_PATH}/replicated-directory.path"
pin_timeout_seconds=14400

latest_path=$(ipfs name resolve --nocache "${ipns_name}")
previous_path=$(cat "${state_file}" 2>/dev/null || true)

if [ "${latest_path}" = "${previous_path}" ]; then
  echo "Replica is up to date: ${latest_path}"
  exit 0
fi

if [ -n "${previous_path}" ] && ipfs pin ls --type=recursive "${previous_path}" > /dev/null 2>&1; then
  timeout "${pin_timeout_seconds}" ipfs pin update --unpin=false "${previous_path}" "${latest_path}"
else
  timeout "${pin_timeout_seconds}" ipfs pin add --progress=false "${latest_path}"
fi

echo "${latest_path}" > "${state_file}.tmp"
mv "${state_file}.tmp" "${state_file}"
echo "Replica updated to: ${latest_path}"
EOF
    sudo chmod +x "$REPLICATION_SCRIPT"
}

# Writes the provide watchdog script at the given path when PROVIDE_WATCHDOG is 'true', or removes it
write_provide_watchdog_script() {
    local script_path="$1"
    if [ "$PROVIDE_WATCHDOG" != "true" ]; then
        sudo rm -f "$script_path"
        return
    fi
    echo ">> Writing the provide watchdog script $script_path"
    sudo mkdir -p "$(dirname "$script_path")"
    sudo tee "$script_path" > /dev/null << "EOF"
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
EOF
    sudo chmod 755 "$script_path"
}

write_replication_timer() {
    echo ">> Writing the replication timer"
    sudo tee /etc/systemd/system/mithril-ipfs-replication.timer > /dev/null << EOF
[Unit]
Description=Immutable archives replication timer

[Timer]
OnBootSec=5min
OnUnitInactiveSec=30min

[Install]
WantedBy=timers.target
EOF
}

start_replication() {
    echo ">> Starting the replication"
    sudo systemctl daemon-reload
    sudo systemctl start --no-block mithril-ipfs-replication.service
    sudo systemctl enable --now mithril-ipfs-replication.timer
}

wait_for_node() {
    local ipfs_command=("$@")
    echo ">> Waiting for the Kubo node to be ready"
    for _ in $(seq 1 30); do
        if "${ipfs_command[@]}" swarm peers > /dev/null 2>&1; then
            return 0
        fi
        sleep 2
    done
    fail "The Kubo node is not ready after 60 seconds."
}

install_kubo_binary() {
    local architecture
    case "$(uname -m)" in
        x86_64) architecture=amd64 ;;
        aarch64) architecture=arm64 ;;
        *) fail "Unsupported architecture $(uname -m)." ;;
    esac

    local archive="kubo_${KUBO_VERSION}_linux-${architecture}.tar.gz"
    local download_dir
    download_dir=$(mktemp -d)

    echo ">> Downloading Kubo $KUBO_VERSION"
    curl --fail -sL -o "$download_dir/$archive" "https://github.com/ipfs/kubo/releases/download/$KUBO_VERSION/$archive"
    curl --fail -sL -o "$download_dir/$archive.sha512" "https://github.com/ipfs/kubo/releases/download/$KUBO_VERSION/$archive.sha512"
    (cd "$download_dir" && sha512sum --quiet -c "$archive.sha512")
    tar -xzf "$download_dir/$archive" -C "$download_dir" --strip-components=1 kubo/ipfs

    sudo mkdir -p "$INSTALL_DIR"
    sudo install -o root -g root -m 755 "$download_dir/ipfs" "$INSTALL_DIR/ipfs"
    rm -rf "$download_dir"
    "$INSTALL_DIR/ipfs" --version
}

setup_binary() {
    local ipfs_node=(sudo -u mithril-ipfs env IPFS_PATH="$REPOSITORY_DIR" "$INSTALL_DIR/ipfs")

    install_kubo_binary

    if ! id mithril-ipfs > /dev/null 2>&1; then
        echo ">> Creating the mithril-ipfs user"
        sudo useradd --system --create-home --home-dir "$REPOSITORY_DIR" --shell /usr/sbin/nologin mithril-ipfs
    fi

    if ! sudo test -f "$REPOSITORY_DIR/config"; then
        echo ">> Initializing the Kubo repository"
        "${ipfs_node[@]}" init --profile server > /dev/null
    fi
    if [ -n "$PUBLIC_IP_ADDRESS" ]; then
        "${ipfs_node[@]}" config --json Addresses.AppendAnnounce "$(announced_addresses)"
    fi
    local setting key value
    for setting in "${NODE_SETTINGS[@]}"; do
        read -r key value <<< "$setting"
        "${ipfs_node[@]}" config --json "$key" "$value"
    done
    "${ipfs_node[@]}" config Internal.ShutdownTimeout "$SHUTDOWN_TIMEOUT"

    # The watchdog is started along the daemon, and stopped with it as it stays in the service cgroup
    local provide_watchdog_lines=""
    write_provide_watchdog_script "$BINARY_PROVIDE_WATCHDOG_SCRIPT"
    if [ "$PROVIDE_WATCHDOG" = "true" ]; then
        printf -v provide_watchdog_lines '\nEnvironment=PATH=%s:/usr/bin:/bin\nExecStartPost=%s' "$INSTALL_DIR" "$BINARY_PROVIDE_WATCHDOG_SCRIPT"
    fi

    echo ">> Writing the Kubo node service"
    sudo tee /etc/systemd/system/mithril-ipfs.service > /dev/null << EOF
[Unit]
Description=IPFS Kubo node service
After=network-online.target
Wants=network-online.target
StartLimitIntervalSec=0

[Service]
Type=simple
Restart=always
RestartSec=60
User=mithril-ipfs
Environment=IPFS_PATH=$REPOSITORY_DIR
LimitNOFILE=65536
ExecStart=$INSTALL_DIR/ipfs daemon --migrate${provide_watchdog_lines}

[Install]
WantedBy=multi-user.target
EOF
    sudo systemctl daemon-reload
    sudo systemctl enable mithril-ipfs.service
    sudo systemctl restart mithril-ipfs.service
    wait_for_node "${ipfs_node[@]}"

    write_replication_script
    echo ">> Writing the replication service"
    sudo tee /etc/systemd/system/mithril-ipfs-replication.service > /dev/null << EOF
[Unit]
Description=Immutable archives replication service
Requires=mithril-ipfs.service
After=mithril-ipfs.service

[Service]
Type=oneshot
User=mithril-ipfs
Environment=IPFS_PATH=$REPOSITORY_DIR
Environment=PATH=$INSTALL_DIR:/usr/bin:/bin
TimeoutStartSec=5h
ExecStart=$REPLICATION_SCRIPT $IPNS_NAME
EOF
}

setup_docker() {
    if docker container inspect "$CONTAINER_NAME" > /dev/null 2>&1; then
        fail "A container named $CONTAINER_NAME already exists, remove it with 'docker rm -f $CONTAINER_NAME'."
    fi

    echo ">> Writing the Kubo node configuration script"
    sudo mkdir -p "$INSTALL_DIR/container-init.d"
    {
        echo "#!/bin/sh"
        echo "set -e"
        echo "ipfs config Addresses.API /ip4/127.0.0.1/tcp/5001"
        echo "ipfs config Addresses.Gateway /ip4/127.0.0.1/tcp/8080"
        echo "ipfs config Internal.ShutdownTimeout $SHUTDOWN_TIMEOUT"
        if [ -n "$PUBLIC_IP_ADDRESS" ]; then
            echo "ipfs config --json Addresses.AppendAnnounce '$(announced_addresses)'"
        fi
        for setting in "${NODE_SETTINGS[@]}"; do
            echo "ipfs config --json $setting"
        done
    } | sudo tee "$INSTALL_DIR/container-init.d/configure-node.sh" > /dev/null

    # The Kubo image runs the scripts of the mounted 'container-init.d' directory before the daemon
    write_provide_watchdog_script "$DOCKER_PROVIDE_WATCHDOG_SCRIPT"
    write_replication_script

    echo ">> Starting the Kubo container"
    docker run -d --quiet --name "$CONTAINER_NAME" --restart always \
        -e IPFS_PROFILE=server \
        -v mithril-ipfs-data:/data/ipfs \
        -v "$INSTALL_DIR/container-init.d:/container-init.d:ro" \
        -v "$REPLICATION_SCRIPT:/usr/local/bin/replicate-immutable-archives.sh:ro" \
        -p 4001:4001 -p 4001:4001/udp \
        "ipfs/kubo:$KUBO_VERSION" > /dev/null
    wait_for_node docker exec "$CONTAINER_NAME" ipfs

    echo ">> Writing the replication service"
    sudo tee /etc/systemd/system/mithril-ipfs-replication.service > /dev/null << EOF
[Unit]
Description=Immutable archives replication service
Requires=docker.service
After=docker.service

[Service]
Type=oneshot
TimeoutStartSec=5h
ExecStart=$(command -v docker) exec $CONTAINER_NAME replicate-immutable-archives.sh $IPNS_NAME
EOF
}

if [ "${1:-}" = "-h" ] || [ "${1:-}" = "--help" ]; then
    print_help
    exit 0
fi

check_variables
if [ -n "$PUBLIC_IP_ADDRESS" ]; then
    announced_addresses > /dev/null
fi
check_dependencies

"setup_$DEPLOYMENT"
write_replication_timer
start_replication

echo ">> Congrats, your IPFS replica is set up! The initial synchronization runs in the background."
echo ">> Follow it with: journalctl -u mithril-ipfs-replication -f"
if [ "$PROVIDE_WATCHDOG" = "true" ]; then
    node_logs="journalctl -u mithril-ipfs"
    [ "$DEPLOYMENT" = "docker" ] && node_logs="docker logs $CONTAINER_NAME"
    echo ">> The provide watchdog logs its restarts with a 'provide-watchdog:' prefix in: $node_logs"
fi
