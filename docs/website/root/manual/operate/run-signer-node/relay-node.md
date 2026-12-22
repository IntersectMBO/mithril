---
sidebar_position: 3
---

import DmqNodeIntro from './_dmq-node-intro.mdx'
import DmqNodeDownload from './_dmq-node-download.mdx'

# Set up the Mithril relay node

## Prerequisites

:::info

Note that this guide works only on a Linux machine.

:::

- Only for the **production** deployment, install a recent version of [`squid-cache`](http://www.squid-cache.org/) (version 6.12+).

## Set up the Mithril relay

:::caution

- For **production** deployment, the setup of the **Mithril relay** is performed on the **Cardano relay** machine

- For **naive** deployment, this step is not necessary.

:::

### Building Squid from source

:::info

- If you have already installed `Squid` via the `apt` package manager, we recommend that you delete it before manually building it from source by running the following commands:

  - `sudo systemctl stop squid`
  - `sudo apt remove squid`
  - `sudo apt autoremove`

- The FAQ for compiling `Squid` is available [here](https://wiki.squid-cache.org/SquidFaq/CompilingSquid)

- You will need a C++ compiler that can be installed with the `sudo apt install build-essential` command.

:::

On the [Squid page with released versions](https://www.squid-cache.org/Versions/), identify the latest stable released version (currently `6.12`) and download it:

```bash
wget https://www.squid-cache.org/Versions/v6/squid-6.12.tar.gz
```

Uncompress the downloaded archive and change the directory:

```bash
tar xzf squid-6.12.tar.gz
cd squid-6.12
```

Then, configure the compilation:

```bash
./configure \
    --prefix=/opt/squid \
    --localstatedir=/opt/squid/var \
    --libexecdir=/opt/squid/lib/squid \
    --datadir=/opt/squid/share/squid \
    --sysconfdir=/etc/squid \
    --with-default-user=squid \
    --with-logdir=/opt/squid/var/log/squid \
    --with-pidfile=/opt/squid/var/run/squid.pid
```

Compile the sources:

```bash
make
```

Install `squid` binary:

```bash
sudo make install
```

Optionally, verify that the version is correct:

```bash
/opt/squid/sbin/squid -v
```

You should see a result like this:

```bash
Squid Cache: Version 6.12
Service Name: squid
configure options:  '--prefix=/opt/squid' '--localstatedir=/opt/squid/var' '--libexecdir=/opt/squid/lib/squid' '--datadir=/opt/squid/share/squid' '--sysconfdir=/etc/squid' '--with-default-user=squid' '--with-logdir=/opt/squid/var/log/squid' '--with-pidfile=/opt/squid/var/run/squid.pid'
```

### Configuring the Squid proxy

:::info

The **Mithril relay** node serves as a forward proxy, relaying traffic between the **Mithril signer** and the **Mithril aggregator**. When appropriately configured, it facilitates the security of the **block-producing** node. You can use `squid` to operate this forward proxy, and this section presents a recommended configuration.

:::

Make a copy of the original configuration:

```bash
sudo cp /etc/squid/squid.conf /etc/squid/squid.conf.bak
```

Prepare the forward proxy configuration file:

```bash
sudo bash -c 'cat > /etc/squid/squid.conf << EOF
# Listening port (port 3132 is recommended)
http_port **YOUR_RELAY_LISTENING_PORT**

# ACL for the internal IP of your block producer node
acl block_producer_internal_ip src **YOUR_BLOCK_PRODUCER_INTERNAL_IP**

# ACL for aggregator endpoint
acl aggregator_domain dstdomain .mithril.network

# ACL for SSL port only
acl SSL_port port 443

# Allowed traffic
http_access allow block_producer_internal_ip aggregator_domain SSL_port

# Do not disclose block producer internal IP
forwarded_for delete

# Turn off via header
via off

# Deny request for original source of a request
follow_x_forwarded_for deny all

# Anonymize request headers
request_header_access signer-node-version allow all
request_header_access mithril-api-version allow all
request_header_access Authorization allow all
request_header_access Proxy-Authorization allow all
request_header_access Cache-Control allow all
request_header_access Content-Length allow all
request_header_access Content-Type allow all
request_header_access Date allow all
request_header_access Host allow all
request_header_access If-Modified-Since allow all
request_header_access Pragma allow all
request_header_access Accept allow all
request_header_access Accept-Charset allow all
request_header_access Accept-Encoding allow all
request_header_access Accept-Language allow all
request_header_access Connection allow all
request_header_access All deny all

# Disable cache
cache deny all

# Deny everything else
http_access deny all

EOF'
```

:::tip

Here is an example of the aforementioned command created with the example set for `release-mainnet`:

```bash
sudo bash -c 'cat > /etc/squid/squid.conf << EOF
# Listening port (port 3132 is recommended)
http_port 3132

# ACL for the internal IP of your block producer node
acl block_producer_internal_ip src 192.168.1.75

# ACL for aggregator endpoint
acl aggregator_domain dstdomain .mithril.network

# ACL for SSL port only
acl SSL_port port 443

# Allowed traffic
http_access allow block_producer_internal_ip aggregator_domain SSL_port

# Do not disclose block producer internal IP
forwarded_for delete

# Turn off via header
via off

# Deny request for original source of a request
follow_x_forwarded_for deny all

# Anonymize request headers
request_header_access signer-node-version allow all
request_header_access mithril-api-version allow all
request_header_access Authorization allow all
request_header_access Proxy-Authorization allow all
request_header_access Cache-Control allow all
request_header_access Content-Length allow all
request_header_access Content-Type allow all
request_header_access Date allow all
request_header_access Host allow all
request_header_access If-Modified-Since allow all
request_header_access Pragma allow all
request_header_access Accept allow all
request_header_access Accept-Charset allow all
request_header_access Accept-Encoding allow all
request_header_access Accept-Language allow all
request_header_access Connection allow all
request_header_access All deny all

# Disable cache
cache deny all

# Deny everything else
http_access deny all

EOF'
```

:::

:::tip

If you are using the same Cardano relay for multiple Cardano block producers, you will need to add a new line per block producer to authorize its internal IP:

```bash
# ACL for the internal IP of your block producer node
acl block_producer_internal_ip src **YOUR_BLOCK_PRODUCER_INTERNAL_IP_1**
acl block_producer_internal_ip src **YOUR_BLOCK_PRODUCER_INTERNAL_IP_2**
acl block_producer_internal_ip src **YOUR_BLOCK_PRODUCER_INTERNAL_IP_3**
```

:::

With this configuration, the proxy will:

- Accept incoming traffic originating from the internal IP of the block-producing machine
- Accept incoming traffic directed to the listening port of the proxy
- Accept incoming HTTPS traffic proxied to `mithril.network` domain hosts
- Anonymize the traffic completely and avoid disclosing any information about the block-producing machine
- Deny all other traffic.

:::info

:::

### Installing the service

Create (or re-use) an unprivileged system user on the machine:

```bash
sudo adduser --system --no-create-home --group squid
```

Change ownership of `/opt/squid/var` directory:

```bash
sudo chown squid -R /opt/squid/var/
sudo chgrp squid -R /opt/squid/var/
```

Create a `/etc/systemd/system/squid.service` description file for the service:

```bash
sudo bash -c 'cat > /etc/systemd/system/squid.service << EOF
[Unit]
Description=Squid service
StartLimitIntervalSec=0

[Service]
Type=simple
Restart=always
RestartSec=60
User=squid
Group=squid
ExecStart=/opt/squid/sbin/squid -f /etc/squid/squid.conf -d5
PIDFile=/opt/squid/var/run/squid.pid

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
sudo systemctl start squid
```

Register the service to start on boot:

```bash
sudo systemctl enable squid
```

Monitor the status of the service:

```bash
systemctl status squid
```

Finally, monitor the logs of the service:

```bash
tail -f /var/log/syslog | grep squid
```

And monitor squid access logs:

```bash
sudo tail -f /opt/squid/var/log/squid/access.log
```

:::tip

If your **Squid service** does not start properly and you have the error message `FATAL: /dev/null (13) Permission denied` in the logs of the service, it means that some permissions need to be fixed following the creation of the new `squid` user by running the following commands:

- `sudo chmod 666 /dev/null`
- `sudo systemctl restart squid`

:::

### Firewall configuration

:::info

We assume that the **Cardano relay** machine is protected by a firewall. Therefore, it is necessary to allow the proxied traffic originating from the **Cardano block producer** through this firewall.
:::

#### About the Cardano relay machine

You need to allow incoming traffic on the listening port of the **Mithril relay** on the **Cardano relay** machine, originating from the **Cardano block producer** machine.

Assuming you are using [`Uncomplicated Firewall`](https://en.wikipedia.org/wiki/Uncomplicated_Firewall) (`0.36+`), the command to open that traffic is:

```bash
sudo ufw allow from **YOUR_BLOCK_PRODUCER_INTERNAL_IP** to any port **YOUR_RELAY_LISTENING_PORT** proto tcp
```

:::tip

Here is an example of the aforementioned command created with the example set for `release-mainnet`:

```bash
sudo ufw allow from 192.168.1.75 to any port 3132 proto tcp
```

:::

Assuming you are using [`Iptables`](https://en.wikipedia.org/wiki/Iptables) (`1.8.7+`), the command to open that traffic is:

```bash
sudo iptables -A INPUT -s **YOUR_BLOCK_PRODUCER_INTERNAL_IP** -p tcp --dport **YOUR_RELAY_LISTENING_PORT** -j ACCEPT
sudo iptables -L -v
sudo service netfilter-persistent save
```

:::tip

Here is an example of the aforementioned command created with the example set for `release-mainnet`:

```bash
sudo iptables -A INPUT -s 192.168.1.75 -p tcp --dport 3132 -j ACCEPT
sudo iptables -L -v
sudo service netfilter-persistent save
```

:::

## Set up the DMQ node (beta)

<DmqNodeIntro />

This section sets up the DMQ node of the **Cardano relay** machine.
For the **production** deployment, the DMQ node of the **Cardano block producer** machine is set up with the [`mithril-setup` command](./setup.md), or in the [Expert setup](./setup.md#set-up-the-dmq-node-beta) section.

:::caution

- Here is the needed information to set up a DMQ node:
  - `**YOUR_DMQ_NODE_SOCKET_PATH**`: replace with the path to the IPC file of the DMQ node
  - `**YOUR_CARDANO_NODE_SOCKET_PATH**`: replace with the path to the IPC file of the Cardano node
  - `**YOUR_CARDANO_SHELLEY_GENESIS_FILE_PATH**`: replace with the path to the Shelley genesis file of the Cardano node
  - `**YOUR_CARDANO_NETWORK_MAGIC**`: replace with the network magic number of your Cardano network
  - `**YOUR_DMQ_NETWORK_MAGIC**`: replace with the network magic number of your DMQ network (the value can be found in the [Mithril networks](../../getting-started/network-configurations.md) table)
  - `**YOUR_DMQ_NODE_RELAY_PUBLIC_ADDRESS**`: replace with the **public** IP address of your DMQ node on the relay machine
  - `**YOUR_DMQ_NODE_RELAY_PORT**`: replace with the listening port of your DMQ node on the relay machine
  - `**YOUR_DMQ_NODE_BLOCK_PRODUCER_INTERNAL_ADDRESS**`: replace with the **internal** IP address of your DMQ node on the block producer machine (this is sensitive information that must not be shared publicly)
  - `**YOUR_DMQ_NODE_BLOCK_PRODUCER_PORT**`: replace with the listening port of your DMQ node on the block producer machine
  - `**YOUR_DMQ_BOOTSTRAP_PEER_ADDRESS**`: replace with the IP address of your DMQ bootstrap peer (the address can be found in the [Mithril networks](../../getting-started/network-configurations.md) table)
  - `**YOUR_DMQ_BOOTSTRAP_PEER_PORT**`: replace with the listening port of your DMQ bootstrap peer (the value can be found in the [Mithril networks](../../getting-started/network-configurations.md) table).

:::

:::tip

Here is an **example** set of values for **release-mainnet** that will be used in this guide in the **tip** boxes to illustrate some commands:

- **YOUR_DMQ_NODE_SOCKET_PATH**: `/dmq/ipc/node.socket`
- **YOUR_CARDANO_NODE_SOCKET_PATH**: `/cardano/ipc/node.socket`
- **YOUR_CARDANO_SHELLEY_GENESIS_FILE_PATH**: `/cardano/config/shelley-genesis.json`
- **YOUR_CARDANO_NETWORK_MAGIC**: `764824073`
- **YOUR_DMQ_NETWORK_MAGIC**: `2912307721`
- **YOUR_DMQ_NODE_RELAY_PUBLIC_ADDRESS**: `34.14.65.160`
- **YOUR_DMQ_NODE_RELAY_PORT**: `6161`
- **YOUR_DMQ_NODE_BLOCK_PRODUCER_INTERNAL_ADDRESS**: `192.168.1.60`
- **YOUR_DMQ_NODE_BLOCK_PRODUCER_PORT**: `6161`
- **YOUR_DMQ_BOOTSTRAP_PEER_ADDRESS**: `35.233.75.24`
- **YOUR_DMQ_BOOTSTRAP_PEER_PORT**: `6161`

:::

### Download the pre-built binary

<DmqNodeDownload />

### Installing the service

#### Move the executable

To move the executable to /opt/dmq, run:

```bash
sudo mkdir -p /opt/dmq
sudo mv dmq-node /opt/dmq
```

#### Create the DMQ node socket directory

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

#### Prepare the configuration file of the DMQ node

- For a **DMQ node on the relay machine**, create a `/opt/dmq/config-relay.json` configuration file:

```bash
bash -c 'cat > /opt/dmq/config-relay.json << EOF
{
  "NetworkMagic": **YOUR_DMQ_NETWORK_MAGIC**,
  "CardanoNetworkMagic": **YOUR_CARDANO_NETWORK_MAGIC**,
  "CardanoNodeSocket": "**YOUR_CARDANO_NODE_SOCKET_PATH**",
  "ShelleyGenesisFile": "**YOUR_CARDANO_SHELLEY_GENESIS_FILE_PATH**",
  "PeerSharing": true,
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
bash -c 'cat > /opt/dmq/config-relay.json << EOF
{
  "NetworkMagic": 2912307721,
  "CardanoNetworkMagic": 764824073,
  "CardanoNodeSocket": "/cardano/ipc/node.socket",
  "ShelleyGenesisFile": "/cardano/config/shelley-genesis.json",
  "PeerSharing": true,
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

#### Prepare the topology file for the DMQ node

:::tip

The DMQ node's topology file follows a similar format to the Cardano node's topology file. More information is available at [Cardano node topology](https://developers.cardano.org/docs/get-started/infrastructure/node/topology/).

:::

:::info

**Which peers should be configured for each DMQ node?**

- The **relay** DMQ node connects to the **DMQ bootstrap peer** from the [Mithril networks](../../getting-started/network-configurations.md) table. This is how your relay discovers and communicates with the rest of the DMQ network.
- The **relay** DMQ node also connects to your own **block producer** DMQ node (using the block producer's **internal** IP address), in a separate group that is not advertised. Without it, the relay only starts pulling the signatures of your block producer after a long delay.
- The **block producer** DMQ node connects **only** to your own **relay** DMQ node (using the relay's **internal** IP address). The block producer should **never** connect directly to external bootstrap peers.

:::

- For a **DMQ node on the relay machine**, create a `/opt/dmq/topology-relay.json` configuration file:

```bash
bash -c 'cat > /opt/dmq/topology-relay.json << EOF
{
  "bootstrapPeers": [],
  "localRoots": [
    {
      "accessPoints": [
        {
          "address": "**YOUR_DMQ_BOOTSTRAP_PEER_ADDRESS**",
          "port": **YOUR_DMQ_BOOTSTRAP_PEER_PORT**,
          "valency": 1
        }
      ],
      "advertise": true,
      "trustable": false,
      "valency": 2
    },
    {
      "accessPoints": [
        {
          "address": "**YOUR_DMQ_NODE_BLOCK_PRODUCER_INTERNAL_ADDRESS**",
          "port": **YOUR_DMQ_NODE_BLOCK_PRODUCER_PORT**
        }
      ],
      "advertise": false,
      "trustable": false,
      "valency": 1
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
bash -c 'cat > /opt/dmq/topology-relay.json << EOF
{
  "bootstrapPeers": [],
  "localRoots": [
    {
      "accessPoints": [
        {
          "address": "35.233.75.24",
          "port": 6161,
          "valency": 1
        }
      ],
      "advertise": true,
      "trustable": false,
      "valency": 2
    },
    {
      "accessPoints": [
        {
          "address": "192.168.1.60",
          "port": 6161
        }
      ],
      "advertise": false,
      "trustable": false,
      "valency": 1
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

#### Set up the service

:::caution

- `User=cardano`:
  Replace this value with the correct user. We assume that the user running the **Cardano node** is `cardano`. The **DMQ node** must imperatively run with the same user.

:::

- For a **DMQ node on the relay machine**, create a `/etc/systemd/system/dmq-relay.service` description file for the service:

```bash
sudo bash -c 'cat > /etc/systemd/system/dmq-relay.service << EOF
[Unit]
Description=DMQ relay service
StartLimitIntervalSec=0

[Service]
Type=simple
Restart=always
RestartSec=60
User=cardano
ExecStart=/opt/dmq/dmq-node --configuration-file /opt/dmq/config-relay.json --topology-file /opt/dmq/topology-relay.json --local-socket **YOUR_DMQ_NODE_SOCKET_PATH** --host-addr **YOUR_DMQ_NODE_RELAY_PUBLIC_ADDRESS** --port **YOUR_DMQ_NODE_RELAY_PORT**

[Install]
WantedBy=multi-user.target
EOF'
```

:::tip

Here is an example of the aforementioned command created with the example set for `release-mainnet`:

```bash
sudo bash -c 'cat > /etc/systemd/system/dmq-relay.service << EOF
[Unit]
Description=DMQ relay service
StartLimitIntervalSec=0

[Service]
Type=simple
Restart=always
RestartSec=60
User=cardano
ExecStart=/opt/dmq/dmq-node --configuration-file /opt/dmq/config-relay.json --topology-file /opt/dmq/topology-relay.json --local-socket /dmq/ipc/node.socket --host-addr 34.14.65.160 --port 6161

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
sudo systemctl start dmq-relay
```

Register the service to start on boot:

```bash
sudo systemctl enable dmq-relay
```

Monitor the status of the service:

```bash
systemctl status dmq-relay.service
```

Finally, monitor the logs of the service:

```bash
tail -f /var/log/syslog | grep dmq-relay
```

### Firewall configuration

You should use a configuration that is very similar to your Cardano nodes' configuration:

- For the **DMQ node on the relay machine**, allow incoming traffic on the listening port of your DMQ relay node from the **Cardano block producer** machine.

:::tip

More information about the recommended firewall configuration of the Cardano node is available at [Cardano firewall configuration](https://developers.cardano.org/docs/operate-a-stake-pool/deployment-scenarios/hardening-server/#7--firewall-configuration).

:::

### Declare your DMQ node as a ledger peer (CIP-155)

:::info

This step is **optional** but **recommended**. It allows other DMQ nodes of the Mithril network to discover your relay automatically through the Cardano ledger, instead of relying solely on the bootstrap peer.

:::

[CIP-155](https://cips.cardano.org/cip/CIP-0155) defines a registry of `SRV` record prefixes that decentralized protocols can use to publish their service endpoints on the Cardano ledger. By declaring an `SRV` record with the `_dmq._mithril._cardano._tcp` prefix on your pool relay domain, your DMQ relay node becomes discoverable as a **ledger peer** by any DMQ node that uses ledger peers.

The declaration requires two steps:

1. Publish an `SRV` record for your **relay** DMQ node under the `_dmq._mithril._cardano._tcp` prefix of your pool domain.
2. Register your pool domain as a multi-host relay in your stake pool registration certificate.

:::caution

Only the **relay** DMQ node must be published as a ledger peer. The **block producer** DMQ node must **never** be exposed.

Here is the needed information to declare your DMQ node as a ledger peer:

- `**YOUR_SPO_DOMAIN_NAME**`: replace with the domain name registered as a multi-host relay in your stake pool registration certificate (for example `example.com`)
- `**YOUR_DMQ_NODE_RELAY_PUBLIC_HOSTNAME**`: replace with the public hostname (A or AAAA record) of your DMQ relay node
- `**YOUR_DMQ_NODE_RELAY_PORT**`: replace with the listening port of your DMQ relay node.

:::

#### Publish the SRV record

Add an `SRV` record to the DNS zone of your pool domain so that `_dmq._mithril._cardano._tcp.**YOUR_SPO_DOMAIN_NAME**` points to your DMQ relay node:

```
_dmq._mithril._cardano._tcp.**YOUR_SPO_DOMAIN_NAME**. 86400 IN SRV 10 5 **YOUR_DMQ_NODE_RELAY_PORT** **YOUR_DMQ_NODE_RELAY_PUBLIC_HOSTNAME**.
```

:::tip

Here is an example for the pool domain `example.com`, with the DMQ relay node reachable at `cardano.example.com` on port `6161`:

```
_dmq._mithril._cardano._tcp.example.com. 86400 IN SRV 10 5 6161 cardano.example.com.
```

The values after `SRV` are the standard priority (`10`), weight (`5`), port (`6161`), and target hostname (`cardano.example.com`). More information is available in [RFC 2782](https://datatracker.ietf.org/doc/html/rfc2782).

:::

#### Register the pool domain as a multi-host relay

Register `**YOUR_SPO_DOMAIN_NAME**` as a multi-host relay of your stake pool so that it is published on the Cardano ledger:

```bash
cardano-cli latest stake-pool registration-certificate \
  ... \
  --multi-host-pool-relay **YOUR_SPO_DOMAIN_NAME**
```

:::info

The `_cardano._tcp` prefix is used by the Cardano node to discover Cardano relays on the same domain, while the `_dmq._mithril._cardano._tcp` prefix is used by the DMQ node to discover Mithril DMQ relays. Both records can coexist on the same pool domain.

:::
