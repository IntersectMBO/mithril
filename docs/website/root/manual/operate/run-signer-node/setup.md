---
sidebar_position: 2
---

import CompiledBinaries from '../../../compiled-binaries.mdx'
import DmqNodeIntro from './_dmq-node-intro.mdx'
import DmqNodeDownload from './_dmq-node-download.mdx'

# Set up the Mithril signer node

:::caution

The `mithril-setup` command is in **beta**.
It supports a Cardano block producer that:

- runs on a Linux machine with `systemd`
- is started with the `--shelley-kes-key` and `--shelley-operational-certificate` options

If your setup differs, for example if your block producer uses a KES agent, or if you prefer to install the nodes yourself, follow the [Expert setup](#expert-setup) section instead.

:::

The `mithril-setup signer` command sets up the **Mithril signer** and the **DMQ node** of the **Cardano block producer** in one run:

1. It reads the settings of the running Cardano node and prefills the configuration of both nodes.
2. You review and complete the values in an interactive table.
3. It writes a setup script, `mithril-signer-setup.sh`, that installs both nodes as `systemd` services.

:::info

For the **production** deployment, the command does not set up the relay side: the **Mithril relay** and the **DMQ node** of each **Cardano relay**.
For now, set up the relay side manually with the [Set up the Mithril relay node](./relay-node.md) page.
The command can't detect the endpoint of your Mithril relay: enter it in the **Relay endpoint** value, for example `http://192.168.1.50:3132`.

:::

## Prerequisites

- Run the setup on the **Cardano block producer** machine, while the Cardano node is running: the command reads the settings of the node from its running process.
- The Cardano node runs as a **stake pool**, with the pool's `operational certificate` and `KES secret key` files.
- The machine runs Linux, with `systemd`, `sudo`, `curl`, `tar` and `jq` (version 1.6+, install it with `apt install jq`).

## Quick setup

On the **Cardano block producer** machine:

1. Install the `mithril-setup` binary of the [latest distribution](https://github.com/IntersectMBO/mithril/releases/latest) in the current directory:

   ```bash
   curl --proto '=https' --tlsv1.2 -sSf https://raw.githubusercontent.com/IntersectMBO/mithril/refs/heads/main/mithril-install.sh | sh -s -- -c mithril-setup -d latest -p "$(pwd)"
   ```

2. Run the command, check the values in the table, then press `Ctrl+S` and `Enter`:

   ```bash
   ./mithril-setup --unstable signer
   ```

   [![Run of the mithril-setup signer command](../images/mithril-setup-signer.gif)](../images/mithril-setup-signer.gif)

3. Run the setup script written by the command (it will ask for `sudo` access):

   ```bash
   ./mithril-signer-setup.sh install
   ```

4. Allow the incoming traffic on the port of the DMQ node (`6161` by default) from your relays only, as described in the [Firewall configuration](#firewall-configuration) section.

5. Verify your deployment by following the [Verify the Mithril signer deployment](./verify.md) page.

The following sections detail each step.

## Generate the setup script

Run the `./mithril-setup --unstable signer` command from the directory where you want the setup script to be written.
The `--unstable` flag is needed while the command is in beta.

Any user can run the command, and the setup script asks for the `sudo` password later, when it needs it.
If the user cannot read some files of the Cardano node, the values read from these files are left empty, and you can enter them during the review.

### Review the values

The command opens a table with the values of the setup:

- The **Origin** column tells where a value comes from: `Discovered` (read from the running Cardano node), `Guessed` (deduced from the Cardano network, for example the aggregator endpoint), `Default` or `User` (entered by you)
- The **Status** column is `OK`, `Not set` (an optional value left empty), `Missing` (a required value left empty) or `Invalid`.

[![Review of the values of the mithril-setup signer command](../images/mithril-setup-signer-review.png)](../images/mithril-setup-signer-review.png)

Move between the values with the `↑` and `↓` keys, and press `Enter` to edit a value.
The description of the selected value and the available keys are shown below the table.

Check these values in particular:

- **Aggregator endpoint**: the command selects the first Mithril network running on your Cardano network. Check that it is the network you want to join in the [Mithril networks](../../getting-started/network-configurations.md) table.
- **Relay endpoint**: never prefilled. Enter the endpoint of your Mithril relay, for example `http://192.168.1.50:3132`.
- **DMQ host address**: the **internal** IP address the DMQ node listens on, prefilled with the address of the Cardano node. It is left empty when the Cardano node listens on every interface: enter the internal IP address of the block producer machine.
- **DMQ relay peers**: the DMQ nodes of your relays, prefilled with the addresses of the relays found in the topology of the Cardano node, on the default DMQ port `6161`. Check that they match the DMQ nodes of your relays. If you leave it empty, the DMQ node is installed without any peer until you set them.
- **Enable metrics server**: `true` by default, with the metrics server listening on `0.0.0.0:9090`. Make sure that this port is not reachable from the internet, or set the value to `false`.

When the values are reviewed, press `Ctrl+S` to go to the **Continue** button, then press `Enter`.
If some values are missing or invalid, a popup lists them: select one and press `Enter` to go to its value.

### If the Cardano node is not detected

When the command finds no Cardano node that it supports, it shows a warning with the reason.
You can still enter all the values yourself in the table, or fix the cause and run the command again:

- `No running Cardano node found`: start the Cardano node, then run the command again.
- `No running Cardano block producer node found among the running nodes`: run the command on the Cardano block producer machine.
- `Several running Cardano block producer nodes found`: enter the values of the block producer of your pool in the table.
- `The running Cardano block producer is not handled by Mithril`, followed by the reason:
  - the node uses a KES agent or a bulk credentials file: the Mithril signer does not support them, it needs a KES secret key file and an operational certificate file
  - the node is started as a non-producing node: run the command on the machine of the active block producer.

Here is the warning shown when no Cardano node runs on the machine:
[![Warning of the mithril-setup signer command when no Cardano node runs](../images/mithril-setup-signer-not-detected.png)](../images/mithril-setup-signer-not-detected.png)

### Get the setup script

When all the values are valid, the command writes the `mithril-signer-setup.sh` script in the current directory, and shows the command to run it:
[![Result of the mithril-setup signer command](../images/mithril-setup-signer-result.png)](../images/mithril-setup-signer-result.png)

The values you reviewed are written at the top of the script.
You can read them, and change them, before running the script.

## Run the setup script

The `./mithril-signer-setup.sh install` command:

1. Checks the required tools and the values
2. Asks for your `sudo` password: only the commands that change the system run as root
3. Downloads the latest Mithril signer and the DMQ node version set in the script
4. Installs them in `/opt/mithril` and `/opt/dmq`, and writes their `systemd` services and the configuration of the DMQ node
5. Starts the DMQ node service, then the Mithril signer service.

The script ends with the status of both services and the steps left to do on the relay side.

:::caution

The setup script installs the `mithril-signer` and `dmq-bp` services.
If a Mithril signer or a DMQ node already runs on the machine, for example under the `cnode-mithril-signer` service name, before running the script:

- stop and disable their services, so that only one Mithril signer runs and the port of the DMQ node (`DMQ_PORT`, `6161` by default) is free for the `dmq-bp` service
- set `DATA_STORES_DIRECTORY` at the top of the script to the stores directory of your current Mithril signer, otherwise the new Mithril signer starts from empty stores and loses its registration for about 2 epochs.

:::

The setup script downloads the binaries of the Mithril signer and of the DMQ node from GitHub.
If the machine has no access to the internet, [use your own binaries](#use-your-own-binaries) instead.
The DMQ node is released for `x86_64` machines only: on another architecture, provide its binary.

:::tip

- Follow the logs of the Mithril signer with `journalctl -u mithril-signer -f`
- Follow the logs of the DMQ node with `journalctl -u dmq-bp -f`
- Show the configuration of the Mithril signer with `cat /opt/mithril/mithril-signer.env`.

:::

## Next steps

1. If you set up the relay side after running the setup script, set `RELAY_ENDPOINT` and `DMQ_RELAY_PEERS` at the top of the script, and run it again.
2. Verify your deployment by following the [Verify the Mithril signer deployment](./verify.md) page.

## Operate the nodes

### Change a value

Change the value at the top of the `mithril-signer-setup.sh` script, and run the script again: it rewrites the services and restarts them.
Do not edit the `/opt/mithril/mithril-signer.env` file of the Mithril signer: the script rewrites it each time it runs.

You can also run the `mithril-setup` command again to generate a new script from the running Cardano node.

:::info

The command replaces the existing `mithril-signer-setup.sh` script, so the values you changed in it are lost.
Copy the script first to keep them.

:::

### Upgrade the nodes

Run the setup script again.
It downloads the Mithril signer of the distribution set in `MITHRIL_DISTRIBUTION` (`latest` by default) and the DMQ node version set in `DMQ_VERSION`, then restarts both services.

To upgrade the DMQ node, set its new version in `DMQ_VERSION` before running the script.

### Rotate the KES keys

:::danger

When the KES keys expire, the Mithril signer cannot register with the Mithril protocol.

:::

After rotating the KES keys of your Cardano block producer:

1. If the new KES secret key file or operational certificate file is at a new location, set it in `KES_SECRET_KEY_PATH` or `OPERATIONAL_CERTIFICATE_PATH` at the top of the setup script, and run the script again. Otherwise, restart the Mithril signer with `sudo systemctl restart mithril-signer`.
2. Check the logs of the Mithril signer and make sure that it registers after restarting (the following log should be displayed: `STATE MACHINE: new cycle: Registered`).

### Use your own binaries

To install a binary you provide instead of downloading it, for example on a machine without access to the internet, or with a Mithril signer [built from the source code](#building-your-own-executable), run:

```bash
./mithril-signer-setup.sh install --mithril-signer-binary-location **PATH_TO_MITHRIL_SIGNER** --dmq-binary-location **PATH_TO_DMQ_NODE**
```

Each option can be used alone: the other binary is then downloaded.

### Uninstall the nodes

Stop and remove the services of the Mithril signer and of the DMQ node:

```bash
./mithril-signer-setup.sh uninstall
```

The binaries, the files of the DMQ node and the stores of the Mithril signer are kept.

## Expert setup

The following sections describe how to set up the Mithril signer and the DMQ node manually, without the `mithril-setup` command.

### Prerequisites

In addition to the [Prerequisites](#prerequisites) at the top of this page:

- To access the file system of the **Cardano block-producing** node for **production** deployment (or of the **Cardano relay** node for **naive** deployment), you will need the following permissions:

  - Read rights on the `Database` folder (specified by the `--database-path` setting of the **Cardano node**)
  - Read and write rights on the `Inter Process Communication` file (typically defined by the `CARDANO_NODE_SOCKET_PATH` environment variable used to launch the **Cardano node**)

- Install a recent version of [`cardano-cli`](https://github.com/IntersectMBO/cardano-node/releases/tag/8.9.1) (version 8.9.1+)

- Install a correctly configured Rust toolchain (latest stable version); you can follow the instructions provided [here](https://www.rust-lang.org/learn/get-started)

- Install build tools `build-essential` and `m4`; for example, on Ubuntu/Debian/Mint, run `sudo apt install build-essential m4`

- Install OpenSSL development libraries; for example, on Ubuntu/Debian/Mint, run `apt install libssl-dev`.

### Set up the Mithril signer node

:::caution

- For **production** deployment, the **Mithril signer** setup is performed on the **Cardano block producer** machine

- For **naive** deployment, the **Mithril signer** setup is performed on the **Cardano relay** machine.

:::

:::info

Compare the version of your Cardano node with the minimum supported versions listed in the [`networks.json`](https://github.com/IntersectMBO/mithril/blob/main/networks.json) file to verify its compatibility with the Mithril signer.

First, check the version of your Cardano node by running the following command:

```bash
cardano-node --version
```

Then, refer to the minimum supported versions listed in the [`networks.json`](https://github.com/IntersectMBO/mithril/blob/main/networks.json) file.

You can also fetch the minimum supported version for your network using the command below:

```bash
wget -q -O - https://raw.githubusercontent.com/IntersectMBO/mithril/main/networks.json | jq -r '."**YOUR_CARDANO_NETWORK**"."cardano-minimum-version"."mithril-signer"'
```

Here is an example for `mainnet`:

```bash
wget -q -O - https://raw.githubusercontent.com/IntersectMBO/mithril/main/networks.json | jq -r '."mainnet"."cardano-minimum-version"."mithril-signer"'
```

:::

#### Building your own executable

##### Download the source file

To download the source from GitHub (HTTPS), run:

```bash
git clone https://github.com/IntersectMBO/mithril.git
```

Or (SSH):

```bash
git clone git@github.com:IntersectMBO/mithril.git
```

##### Build the Mithril signer binary

First, switch to build a branch/tag:

```bash
# **YOUR_BUILD_BRANCH_OR_TAG** depends on the Mithril network you target,
# please refer to the **Build from** column of the **Mithril networks** section
git checkout **YOUR_BUILD_BRANCH_OR_TAG**
```

Then, change the directory:

```bash
cd mithril/mithril-signer
```

Run tests (optional):

```bash
make test
```

Finally, build the executable:

```bash
make build
```

#### Download the pre-built binary

<CompiledBinaries node="mithril-signer"/>

#### Verifying the binary

##### Verify the version of the binary

You can check that the Mithril signer binary is running the correct version by running:

```bash
./mithril-signer -V
```

You should see something like:

```bash
mithril-signer 0.2.0
```

:warning: Please verify that the displayed version matches the version described in the release/pre-release notes (refer to the **Build from** column in the **Mithril networks** section).

##### Verify the build

Check that the Mithril signer binary is working correctly by running the help function:

```bash
./mithril-signer -h
```

You should see:

```bash
An implementation of a Mithril signer

Usage: mithril-signer [OPTIONS]

Options:
  -r, --run-mode <RUN_MODE>
          Run Mode [env: RUN_MODE=] [default: dev]
  -v, --verbose...
          Verbosity level, add more v to increase
  -c, --configuration-dir <CONFIGURATION_DIR>
          Directory where the configuration file is located [default: ./config]
      --disable-digests-cache
          Disable immutables digests cache
      --reset-digests-cache
          If set the existing immutables digests cache will be reset
  -h, --help
          Print help information (use `--help` for more detail)
  -V, --version
          Print version information
```

:::tip

If you wish to delve deeper, you can access logs at various levels from the Mithril signer:

- Add `-v` for some logs (WARN)
- Add `-vv` for more logs (INFO)
- Add `-vvv` for even more logs (DEBUG)
- Add `-vvvv` for all logs (TRACE).

:::

#### Installing the service

##### Move the executable

To move the executable to /opt/mithril, run:

```bash
sudo mkdir -p /opt/mithril
sudo mv mithril-signer /opt/mithril
```

##### Set up the service

:::info
For Signer in version **1.2.1 and later**, since protocol configuration is now **decentralized**, the mechanism to retrieve protocol configuration has changed.
Setting up `PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG` as described in the following steps will allow the signer to retrieve this information on the Cardano Chain.
:::

:::caution

- `User=cardano`:
  Replace this value with the correct user. Here, we assume that the user running the **Cardano node** is `cardano`. The **Mithril signer** must imperatively run with the same user.

- In the `/opt/mithril/mithril-signer.env` env file:
  - `KES_SECRET_KEY_PATH=/cardano/keys/kes.skey`: replace `/cardano/keys/kes.skey` with the path to your Cardano `KES secret key` file
  - `OPERATIONAL_CERTIFICATE_PATH=/cardano/cert/opcert.cert`: replace `/cardano/cert/opcert.cert` with the path to your Cardano `operational certificate` file
  - `DB_DIRECTORY=/cardano/db`: replace `/cardano/db` with the path to the database folder of the **Cardano node** (the one in `--database-path`)
  - `CARDANO_NODE_SOCKET_PATH=/cardano/ipc/node.socket`: replace with the path to the IPC file (`CARDANO_NODE_SOCKET_PATH` env var)
  - `CARDANO_CLI_PATH=/app/bin/cardano-cli`: replace with the path to the `cardano-cli` executable
  - `DATA_STORES_DIRECTORY=/opt/mithril/stores`: replace with the path to a folder where the **Mithril signer** will store its data (eg, `/opt/mithril/stores`)
  - `STORE_RETENTION_LIMIT`: if set, this will limit the number of records in some internal stores (5 is a good fit)
  - `ERA_READER_ADAPTER_TYPE=cardano-chain`: replace `cardano-chain` with the era reader adapter type used in your Mithril network
  - `ERA_READER_ADAPTER_PARAMS={"address": "...", "verification_key": "..."}`: replace `{"address": "...", "verification_key": "..."}` with the era reader parameters that you need to compute by running the command `jq -nc --arg address $(wget -q -O - **YOUR_ERA_READER_ADDRESS**) --arg verification_key $(wget -q -O - **YOUR_ERA_READER_VERIFICATION_KEY**) '{"address": $address, "verification_key": $verification_key}'`
  - `PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG`: JSON encoded parameters for the protocol configuration reader adapter. For `cardano-chain` type, compute using: `jq -nc --arg address $(wget -q -O - **YOUR_PROTOCOL_CONFIGURATION_READER_ADDRESS**) --arg verification_key $(wget -q -O - **YOUR_PROTOCOL_CONFIGURATION_READER_VERIFICATION_KEY**) '{"type": "cardano-chain", "address": $address, "verification_key": $verification_key}'` (URLs can be found in the [Network configurations](../../getting-started/network-configurations.md))
  - `RELAY_ENDPOINT=http://192.168.1.50:3132` **(optional)**: this is the endpoint of the **Mithril relay**, which is required for **production** deployment only. For **naive** deployment, do not set this variable in your environment file.

:::

:::tip

Here is an **example** set of values for **release-mainnet** that will be used in this guide in the **tip** boxes to illustrate some commands:

- **YOUR_KES_SECRET_KEY_PATH**: `/cardano/keys/kes.skey`
- **YOUR_OPERATIONAL_CERTIFICATE_PATH**: `/cardano/keys/node.cert`
- **YOUR_CARDANO_NETWORK**: `mainnet`
- **YOUR_AGGREGATOR_ENDPOINT**: `https://aggregator.release-mainnet.api.mithril.network/aggregator`
- **YOUR_ERA_READER_ADAPTER_TYPE**: `cardano-chain`
- **YOUR_ERA_READER_ADAPTER_PARAMS**: `{"address": "addr1qy72kwgm6kypyc5maw0h8mfagwag8wjnx6emgfnsnhqaml6gx7gg4tzplw9l32nsgclqax7stc4u6c5dn0ctljwscm2sqv0teg", "verification_key": "5b31312c3133342c3231352c37362c3134312c3232302c3131312c3135342c36332c3233302c3131342c31322c38372c37342c39342c3137322c3133322c32372c39362c3138362c3132362c3137382c31392c3131342c33302c3234332c36342c3134312c3131302c38332c38362c31395d"}`
- **PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG**: `{"type": "cardano-chain", "address": "addr1v9lsegaw82vh9w37km08s8szleet6adw82xzl8wjujpcyxq84hq9a", "verification_key": "5b3134392c3133392c38352c38302c32342c3130352c3130382c3138332c33352c33382c33382c34342c37332c3130312c3136392c35352c372c37382c302c3136372c3231302c31392c31392c3138372c3134312c37352c3134352c36392c31312c3234382c3132322c31305d"}`
- **YOUR_RELAY_ENDPOINT**: `192.168.1.50`
- **YOUR_RELAY_LISTENING_PORT**: `3132`
- **YOUR_BLOCK_PRODUCER_INTERNAL_IP**: `192.168.1.75`
- **YOUR_SIGNER_LOGS_PATH**: `/var/log/syslog`
- **YOUR_PARTY_ID**: `pool1hp72sauk0g0yqm4dzllz0pz6j93gewhllkzphn4hykkfmne43y`

:::

First, create an environment file that the service will use:

- For **production** deployment:

```bash
sudo bash -c 'cat > /opt/mithril/mithril-signer.env << EOF
KES_SECRET_KEY_PATH=**YOUR_KES_SECRET_KEY_PATH**
OPERATIONAL_CERTIFICATE_PATH=**YOUR_OPERATIONAL_CERTIFICATE_PATH**
NETWORK=**YOUR_CARDANO_NETWORK**
AGGREGATOR_ENDPOINT=**YOUR_AGGREGATOR_ENDPOINT**
RUN_INTERVAL=60000
DB_DIRECTORY=/cardano/db
CARDANO_NODE_SOCKET_PATH=/cardano/ipc/node.socket
CARDANO_CLI_PATH=/app/bin/cardano-cli
DATA_STORES_DIRECTORY=/opt/mithril/stores
STORE_RETENTION_LIMIT=5
ERA_READER_ADAPTER_TYPE=**YOUR_ERA_READER_ADAPTER_TYPE**
ERA_READER_ADAPTER_PARAMS=**YOUR_ERA_READER_ADAPTER_PARAMS**
PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG=**YOUR_PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG**
RELAY_ENDPOINT=**YOUR_RELAY_ENDPOINT**
EOF'
```

:::tip

Here is an example of the aforementioned command created with the example set for `release-mainnet`:

```bash
sudo bash -c 'cat > /opt/mithril/mithril-signer.env << EOF
KES_SECRET_KEY_PATH=/cardano/keys/kes.skey
OPERATIONAL_CERTIFICATE_PATH=/cardano/keys/node.cert
NETWORK=mainnet
AGGREGATOR_ENDPOINT=https://aggregator.release-mainnet.api.mithril.network/aggregator
RUN_INTERVAL=60000
DB_DIRECTORY=/cardano/db
CARDANO_NODE_SOCKET_PATH=/cardano/ipc/node.socket
CARDANO_CLI_PATH=/app/bin/cardano-cli
DATA_STORES_DIRECTORY=/opt/mithril/stores
STORE_RETENTION_LIMIT=5
ERA_READER_ADAPTER_TYPE=cardano-chain
ERA_READER_ADAPTER_PARAMS={"address": "addr1qy72kwgm6kypyc5maw0h8mfagwag8wjnx6emgfnsnhqaml6gx7gg4tzplw9l32nsgclqax7stc4u6c5dn0ctljwscm2sqv0teg", "verification_key": "5b31312c3133342c3231352c37362c3134312c3232302c3131312c3135342c36332c3233302c3131342c31322c38372c37342c39342c3137322c3133322c32372c39362c3138362c3132362c3137382c31392c3131342c33302c3234332c36342c3134312c3131302c38332c38362c31395d"}
PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG={"type": "cardano-chain", "address": "addr1v9lsegaw82vh9w37km08s8szleet6adw82xzl8wjujpcyxq84hq9a", "verification_key": "5b3134392c3133392c38352c38302c32342c3130352c3130382c3138332c33352c33382c33382c34342c37332c3130312c3136392c35352c372c37382c302c3136372c3231302c31392c31392c3138372c3134312c37352c3134352c36392c31312c3234382c3132322c31305d"}
RELAY_ENDPOINT=http://192.168.1.50:3132
EOF'
```

:::

- For **naive** deployment:

```bash
sudo bash -c 'cat > /opt/mithril/mithril-signer.env << EOF
KES_SECRET_KEY_PATH=**YOUR_KES_SECRET_KEY_PATH**
OPERATIONAL_CERTIFICATE_PATH=**YOUR_OPERATIONAL_CERTIFICATE_PATH**
NETWORK=**YOUR_CARDANO_NETWORK**
AGGREGATOR_ENDPOINT=**YOUR_AGGREGATOR_ENDPOINT**
RUN_INTERVAL=60000
DB_DIRECTORY=/cardano/db
CARDANO_NODE_SOCKET_PATH=/cardano/ipc/node.socket
CARDANO_CLI_PATH=/app/bin/cardano-cli
DATA_STORES_DIRECTORY=/opt/mithril/stores
STORE_RETENTION_LIMIT=5
ERA_READER_ADAPTER_TYPE=**YOUR_ERA_READER_ADAPTER_TYPE**
ERA_READER_ADAPTER_PARAMS=**YOUR_ERA_READER_ADAPTER_PARAMS**
PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG=**YOUR_PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG**
EOF'
```

:::tip

Here is an example of the aforementioned command created with the example set for `release-mainnet`:

```bash
sudo bash -c 'cat > /opt/mithril/mithril-signer.env << EOF
KES_SECRET_KEY_PATH=/cardano/keys/kes.skey
OPERATIONAL_CERTIFICATE_PATH=/cardano/keys/node.cert
NETWORK=mainnet
AGGREGATOR_ENDPOINT=https://aggregator.release-mainnet.api.mithril.network/aggregator
RUN_INTERVAL=60000
DB_DIRECTORY=/cardano/db
CARDANO_NODE_SOCKET_PATH=/cardano/ipc/node.socket
CARDANO_CLI_PATH=/app/bin/cardano-cli
DATA_STORES_DIRECTORY=/opt/mithril/stores
STORE_RETENTION_LIMIT=5
ERA_READER_ADAPTER_TYPE=cardano-chain
ERA_READER_ADAPTER_PARAMS={"address": "addr1qy72kwgm6kypyc5maw0h8mfagwag8wjnx6emgfnsnhqaml6gx7gg4tzplw9l32nsgclqax7stc4u6c5dn0ctljwscm2sqv0teg", "verification_key": "5b31312c3133342c3231352c37362c3134312c3232302c3131312c3135342c36332c3233302c3131342c31322c38372c37342c39342c3137322c3133322c32372c39362c3138362c3132362c3137382c31392c3131342c33302c3234332c36342c3134312c3131302c38332c38362c31395d"}
PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG={"type": "cardano-chain", "address": "addr1v9lsegaw82vh9w37km08s8szleet6adw82xzl8wjujpcyxq84hq9a", "verification_key": "5b3134392c3133392c38352c38302c32342c3130352c3130382c3138332c33352c33382c33382c34342c37332c3130312c3136392c35352c372c37382c302c3136372c3231302c31392c31392c3138372c3134312c37352c3134352c36392c31312c3234382c3132322c31305d"}
EOF'
```

:::

Then, create a `/etc/systemd/system/mithril-signer.service` description file for the service:

```bash
sudo bash -c 'cat > /etc/systemd/system/mithril-signer.service << EOF
[Unit]
Description=Mithril signer service
StartLimitIntervalSec=0

[Service]
Type=simple
Restart=always
RestartSec=60
User=cardano
EnvironmentFile=/opt/mithril/mithril-signer.env
ExecStart=/opt/mithril/mithril-signer -vvv

[Install]
WantedBy=multi-user.target
EOF'
```

Reload the service configuration (optional):

```bash
sudo systemctl daemon-reload
```

Then, start the service:

```bash
sudo systemctl start mithril-signer
```

Register the service to start on boot:

```bash
sudo systemctl enable mithril-signer
```

:::tip

If you deployed the signer with the [guild-operators](https://github.com/cardano-community/guild-operators) scripts (`mithril-signer.sh -d`), the `cnode-mithril-signer.service` is bound to `cnode.service` but installed under `multi-user.target`: stopping and then starting the Cardano node leaves the signer stopped.

The fix is being deployed by the guild-operators ([PR #1915](https://github.com/cardano-community/guild-operators/pull/1915)): once it is available, update your scripts and run `mithril-signer.sh -d` again.

In the meantime, install the signer service under the Cardano node service and start it (replace `cnode` with your `CNODE_VNAME` if you changed it):

```bash
sudo sed -i 's/^WantedBy=multi-user.target$/WantedBy=cnode.service/' /etc/systemd/system/cnode-mithril-signer.service
sudo systemctl daemon-reload
sudo systemctl reenable cnode-mithril-signer.service
sudo systemctl start cnode-mithril-signer.service
```

:::

Monitor the status of the service:

```bash
systemctl status mithril-signer.service
```

Finally, monitor the logs of the service:

```bash
tail -f /var/log/syslog | grep mithril-signer
```

#### Activate a Prometheus endpoint

The Mithril signer node can expose basic metrics on a Prometheus endpoint, which is not activated by default.

| Metrics                                                         | Description                                                                         |
| --------------------------------------------------------------- | ----------------------------------------------------------------------------------- |
| **mithril_signer_signer_registration_success_since_startup**    | Number of successful signer registrations since startup on a Mithril signer node    |
| **mithril_signer_signer_registration_total_since_startup**      | Number of signer registrations since startup on a Mithril signer node               |
| **mithril_signer_signer_registration_success_last_epoch**       | Latest epoch at which signer successfully registered on a Mithril signer node       |
| **mithril_signer_signature_registration_success_since_startup** | Number of successful signature registrations since startup on a Mithril signer node |
| **mithril_signer_signature_registration_total_since_startup**   | Number of signature registrations since startup on a Mithril signer node            |
| **mithril_signer_signature_registration_success_last_epoch**    | Latest epoch at which signature successfully registered on a Mithril signer node    |
| **mithril_signer_runtime_cycle_success_since_startup**          | Number of successful runtime cycles since startup on a Mithril signer node          |
| **mithril_signer_runtime_cycle_total_since_startup**            | Number of runtime cycles since startup on a Mithril signer node                     |

To expose metrics on the endpoint, append the following environment variable to your environment file. In that case, the metrics server will listen on the `9090` port:

```bash
sudo bash -c 'cat >> /opt/mithril/mithril-signer.env << EOF
ENABLE_METRICS_SERVER=true
EOF'
```

You can also specify a custom listen IP address and port for the metrics server:

```bash
sudo bash -c 'cat >> /opt/mithril/mithril-signer.env << EOF
ENABLE_METRICS_SERVER=true
METRICS_SERVER_IP=**YOUR_METRICS_SERVER_IP**
METRICS_SERVER_PORT=**YOUR_METRICS_SERVER_PORT**
EOF'
```

:::tip

Here is an example that reproduces the default configuration for the Prometheus server:

```bash
sudo bash -c 'cat >> /opt/mithril/mithril-signer.env << EOF
ENABLE_METRICS_SERVER=true
METRICS_SERVER_IP=0.0.0.0
METRICS_SERVER_PORT=9090
EOF'
```

:::

:::info

When activated, the metrics endpoint will be accessible at the `http://**YOUR_METRICS_SERVER_IP**:**YOUR_METRICS_SERVER_PORT**/metrics` location, which translates to [`http://0.0.0.0:9090/metrics`](http://0.0.0.0:9090/metrics) with the default configuration.

:::

:::info

See this [Grafana template](https://grafana.com/grafana/dashboards/20776-mithril-signer/), which helps to easily set up a dashboard for this Prometheus endpoint (ID 20776).

:::

#### Rotating the KES keys

:::danger

When the KES keys expire, the Mithril signer cannot register with the Mithril protocol.

:::

After rotating the KES keys on your Cardano block producer, we recommend following this upgrade procedure for your Mithril signer node:

1. Update the `KES_SECRET_KEY_PATH` entry of your environment file to reflect the location of the **new KES secret key file**
2. Update the `OPERATIONAL_CERTIFICATE_PATH` entry of your environment file to reflect the location of the **new operational certificate file**
3. Restart your Mithril signer service with the following command:

```bash
sudo systemctl restart mithril-signer
```

4. Check the logs of your signer node and make sure that it has successfully registered after restarting (the following log should be displayed: `STATE MACHINE: new cycle: Registered`).

### Set up the DMQ node (beta)

<DmqNodeIntro />

This section sets up the DMQ node of the **Cardano block producer** machine, for the **production** deployment.
The DMQ node of the **Cardano relay** machine is set up in the [Set up the Mithril relay node](./relay-node.md#set-up-the-dmq-node-beta) page.

:::info

**Which DMQ node socket path should I use in the Mithril signer configuration?**

The Mithril signer must connect to the DMQ node socket that is on the **same machine** where the signer is running:

- For **production** deployment: use the **block-producer** DMQ node socket path (since the Mithril signer runs on the block producer machine)
- For **naive** deployment: use the **relay** DMQ node socket path (since the Mithril signer runs on the relay machine).

:::

:::caution

- Here is the needed information to set up a DMQ node:
  - `**YOUR_DMQ_NODE_SOCKET_PATH**`: replace with the path to the IPC file of the DMQ node
  - `**YOUR_CARDANO_NODE_SOCKET_PATH**`: replace with the path to the IPC file of the Cardano node
  - `**YOUR_CARDANO_SHELLEY_GENESIS_FILE_PATH**`: replace with the path to the Shelley genesis file of the Cardano node
  - `**YOUR_CARDANO_NETWORK_MAGIC**`: replace with the network magic number of your Cardano network
  - `**YOUR_DMQ_NETWORK_MAGIC**`: replace with the network magic number of your DMQ network (the value can be found in the [Mithril networks](../../getting-started/network-configurations.md) table)
  - `**YOUR_DMQ_NODE_RELAY_INTERNAL_ADDRESS**`: replace with the **internal** IP address of your DMQ node on the relay machine
  - `**YOUR_DMQ_NODE_RELAY_PORT**`: replace with the listening port of your DMQ node on the relay machine
  - `**YOUR_DMQ_NODE_BLOCK_PRODUCER_INTERNAL_ADDRESS**`: replace with the **internal** IP address of your DMQ node on the block producer machine (this is sensitive information that must not be shared publicly)
  - `**YOUR_DMQ_NODE_BLOCK_PRODUCER_PORT**`: replace with the listening port of your DMQ node on the block producer machine.

:::

:::tip

Here is an **example** set of values for **release-mainnet** that will be used in this guide in the **tip** boxes to illustrate some commands:

- **YOUR_DMQ_NODE_SOCKET_PATH**: `/dmq/ipc/node.socket`
- **YOUR_CARDANO_NODE_SOCKET_PATH**: `/cardano/ipc/node.socket`
- **YOUR_CARDANO_SHELLEY_GENESIS_FILE_PATH**: `/cardano/config/shelley-genesis.json`
- **YOUR_CARDANO_NETWORK_MAGIC**: `764824073`
- **YOUR_DMQ_NETWORK_MAGIC**: `2912307721`
- **YOUR_DMQ_NODE_RELAY_INTERNAL_ADDRESS**: `192.168.1.30`
- **YOUR_DMQ_NODE_RELAY_PORT**: `6161`
- **YOUR_DMQ_NODE_BLOCK_PRODUCER_INTERNAL_ADDRESS**: `192.168.1.60`
- **YOUR_DMQ_NODE_BLOCK_PRODUCER_PORT**: `6161`

:::

#### Download the pre-built binary

<DmqNodeDownload />

#### Installing the service

##### Move the executable

To move the executable to /opt/dmq, run:

```bash
sudo mkdir -p /opt/dmq
sudo mv dmq-node /opt/dmq
```

##### Create the DMQ node socket directory

Create the directory that will hold the DMQ node IPC socket file:

```bash
sudo mkdir -p $(dirname **YOUR_DMQ_NODE_SOCKET_PATH**)
sudo chown cardano:cardano $(dirname **YOUR_DMQ_NODE_SOCKET_PATH**)
```

:::tip

Here is an example of the aforementioned command created with the example set for `release-mainnet`:

```bash
sudo mkdir -p $(dirname /dmq/ipc/node.socket)
sudo chown cardano:cardano $(dirname /dmq/ipc/node.socket)
```

:::

##### Prepare the configuration file of the DMQ node

- For a **DMQ node on the block-producer machine**, create a `/opt/dmq/config-bp.json` configuration file:

```bash
bash -c 'cat > /opt/dmq/config-bp.json << EOF
{
  "NetworkMagic": **YOUR_DMQ_NETWORK_MAGIC**,
  "CardanoNetworkMagic": **YOUR_CARDANO_NETWORK_MAGIC**,
  "CardanoNodeSocket": "**YOUR_CARDANO_NODE_SOCKET_PATH**",
  "ShelleyGenesisFile": "**YOUR_CARDANO_SHELLEY_GENESIS_FILE_PATH**",
  "PeerSharing": false,
  "PeerSelectionCounters": true,
  "TraceOptions": {
    "": {
      "backends": [
        "Stdout MachineFormat",
        "PrometheusSimple suffix 127.0.0.1 12000"
      ],
      "severity": "Info"
    }
  }
}
EOF'
```

:::tip

Here is an example of the aforementioned command created with the example set for `release-mainnet`:

```bash
bash -c 'cat > /opt/dmq/config-bp.json << EOF
{
  "NetworkMagic": 2912307721,
  "CardanoNetworkMagic": 764824073,
  "CardanoNodeSocket": "/cardano/ipc/node.socket",
  "ShelleyGenesisFile": "/cardano/config/shelley-genesis.json",
  "PeerSharing": false,
  "PeerSelectionCounters": true,
  "TraceOptions": {
    "": {
      "backends": [
        "Stdout MachineFormat",
        "PrometheusSimple suffix 127.0.0.1 12000"
      ],
      "severity": "Info"
    }
  }
}
EOF'
```

:::

##### Prepare the topology file for the DMQ node

:::tip

The DMQ node's topology file follows a similar format to the Cardano node's topology file. More information is available at [Cardano node topology](https://developers.cardano.org/docs/get-started/infrastructure/node/topology/).

:::

:::info

**Which peers should be configured for each DMQ node?**

- The **relay** DMQ node connects to the **DMQ bootstrap peer** from the [Mithril networks](../../getting-started/network-configurations.md) table. This is how your relay discovers and communicates with the rest of the DMQ network.
- The **relay** DMQ node also connects to your own **block producer** DMQ node (using the block producer's **internal** IP address), in a separate group that is not advertised. Without it, the relay only starts pulling the signatures of your block producer after a long delay.
- The **block producer** DMQ node connects **only** to your own **relay** DMQ node (using the relay's **internal** IP address). The block producer should **never** connect directly to external bootstrap peers.

:::

- For a **DMQ node on the block-producer machine**, create a `/opt/dmq/topology-bp.json` configuration file:

```bash
bash -c 'cat > /opt/dmq/topology-bp.json << EOF
{
  "bootstrapPeers": [],
  "localRoots": [
    {
      "accessPoints": [
        {
          "address": "**YOUR_DMQ_NODE_RELAY_INTERNAL_ADDRESS**",
          "port": **YOUR_DMQ_NODE_RELAY_PORT**,
          "valency": 1
        }
      ],
      "advertise": false,
      "trustable": false,
      "valency": 2
    }
  ],
  "peerSnapshotFile": null,
  "publicRoots": [
    {
      "accessPoints": [],
      "advertise": false
    }
  ]
}
EOF'
```

:::tip

Here is an example of the aforementioned command created with the example set for `release-mainnet`:

```bash
bash -c 'cat > /opt/dmq/topology-bp.json << EOF
{
  "bootstrapPeers": [],
  "localRoots": [
    {
      "accessPoints": [
        {
          "address": "192.168.1.30",
          "port": 6161,
          "valency": 1
        }
      ],
      "advertise": false,
      "trustable": false,
      "valency": 2
    }
  ],
  "peerSnapshotFile": null,
  "publicRoots": [
    {
      "accessPoints": [],
      "advertise": false
    }
  ]
}
EOF'
```

:::

##### Set up the service

:::caution

- `User=cardano`:
  Replace this value with the correct user. We assume that the user running the **Cardano node** is `cardano`. The **DMQ node** must imperatively run with the same user.

:::

- For a **DMQ node on the block-producer machine**, create a `/etc/systemd/system/dmq-bp.service` description file for the service:

```bash
sudo bash -c 'cat > /etc/systemd/system/dmq-bp.service << EOF
[Unit]
Description=DMQ block-producer service
StartLimitIntervalSec=0

[Service]
Type=simple
Restart=always
RestartSec=60
User=cardano
ExecStart=/opt/dmq/dmq-node --configuration-file /opt/dmq/config-bp.json --topology-file /opt/dmq/topology-bp.json --local-socket **YOUR_DMQ_NODE_SOCKET_PATH** --host-addr **YOUR_DMQ_NODE_BLOCK_PRODUCER_INTERNAL_ADDRESS** --port **YOUR_DMQ_NODE_BLOCK_PRODUCER_PORT**

[Install]
WantedBy=multi-user.target
EOF'
```

:::tip

Here is an example of the aforementioned command created with the example set for `release-mainnet`:

```bash
sudo bash -c 'cat > /etc/systemd/system/dmq-bp.service << EOF
[Unit]
Description=DMQ block-producer service
StartLimitIntervalSec=0

[Service]
Type=simple
Restart=always
RestartSec=60
User=cardano
ExecStart=/opt/dmq/dmq-node --configuration-file /opt/dmq/config-bp.json --topology-file /opt/dmq/topology-bp.json --local-socket /dmq/ipc/node.socket --host-addr 192.168.1.60 --port 6161

[Install]
WantedBy=multi-user.target
EOF'
```

:::

Reload the service configuration (optional):

```bash
sudo systemctl daemon-reload
```

Then, start the service:

```bash
sudo systemctl start dmq-bp
```

Register the service to start on boot:

```bash
sudo systemctl enable dmq-bp
```

Monitor the status of the service:

```bash
systemctl status dmq-bp.service
```

Finally, monitor the logs of the service:

```bash
tail -f /var/log/syslog | grep dmq-bp
```

#### Update the configuration of the Mithril signer

The Mithril signer node must be configured to use the DMQ node. The socket path to use depends on your deployment model:

- For **production** deployment: use the **block-producer** DMQ node socket path (the Mithril signer runs on the block producer machine)
- For **naive** deployment: use the **relay** DMQ node socket path (the Mithril signer runs on the relay machine).

```bash
sudo bash -c 'cat >> /opt/mithril/mithril-signer.env << EOF
DMQ_NODE_SOCKET_PATH=**YOUR_DMQ_NODE_SOCKET_PATH**
EOF'
```

:::tip

Here is an example of the aforementioned command created with the example set for `release-mainnet`:

```bash
sudo bash -c 'cat >> /opt/mithril/mithril-signer.env << EOF
DMQ_NODE_SOCKET_PATH=/dmq/ipc/node.socket
EOF'
```

:::

#### Firewall configuration

You should use a configuration that is very similar to your Cardano nodes' configuration:

- For the **DMQ node on the block-producer machine**, allow incoming traffic on the listening port of your DMQ block-producer node from the **DMQ relay** machine only.

:::tip

More information about the recommended firewall configuration of the Cardano node is available at [Cardano firewall configuration](https://developers.cardano.org/docs/operate-a-stake-pool/deployment-scenarios/hardening-server/#7--firewall-configuration).

:::
