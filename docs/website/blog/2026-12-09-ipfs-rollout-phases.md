---
title: Progressive rollout of the IPFS distribution of the immutable files
authors:
  - name: Mithril Team
tags: [ipfs, cardano-database, client, aggregator, unstable, distribution, 2650]
---

### Progressive rollout of the IPFS distribution of the immutable files

With the [`2650.0`](https://github.com/IntersectMBO/mithril/releases/tag/2650.0) distribution, the immutable files of the Cardano database are distributed through **IPFS** on the `pre-release-preview` network, next to the cloud storage. This post explains how the share of the downloads served by IPFS will grow over the next distributions.

:::warning

The distribution of the immutable files through IPFS is an **unstable** feature: it requires the `--unstable` flag of the client CLI or the `unstable` feature of the client library.

:::

#### Why a progressive rollout?

IPFS lowers the cost of the cloud storage and makes the distribution of the Cardano database rely on more than the Mithril infrastructure, but only once the community seeds the archives. As long as the Mithril IPFS node is the only seeder, a download through IPFS is at best equivalent to a download from the cloud storage.

The share of the downloads served by IPFS must therefore grow with the number of seeders, without degrading the downloads.

#### How is the share controlled?

Each Mithril aggregator advertises an **IPFS share** in its `/` route: the percentage of the immutable files of a download that the client tries to fetch from IPFS first.

- The client draws at random which immutable files are downloaded from IPFS first, according to the share
- Every immutable file keeps both locations, so a file that cannot be fetched from IPFS falls back to the cloud storage
- The share is set per network, and can be changed without a new distribution
- A share of `0` sends every download to the cloud storage first.

#### The rollout phases

| Phase                   | Software                                                               | Traffic                                                                   |
| ----------------------- | ---------------------------------------------------------------------- | ------------------------------------------------------------------------- |
| **1. Unstable**         | The feature is behind the `unstable` flag of the client                | Only the users who opt in, on the test networks                           |
| **2. Feature complete** | The feature is available to every user of the client, without the flag | The share grows step by step on `mainnet`, and stays low on test networks |
| **3. Stable**           | The feature is advertised as stable                                    | The share keeps growing, the cloud storage stays as the fallback          |

The rollout is in **phase 1** with this distribution:

- The Mithril aggregator of the `pre-release-preview` network uploads the immutable files to IPFS and publishes their directory with the `/ipns/immutables.pre-release-preview.api.mithril.network` name
- The Mithril client CLI downloads through a Kubo node that it runs for the duration of the download (`--ipfs-managed-node` option) or through a running Kubo node (`--ipfs-rpc-url` option), see the [client CLI documentation](https://mithril.network/doc/manual/develop/nodes/mithril-client#ipfs-download)
- The `release-preprod` and `release-mainnet` networks do not distribute the immutable files through IPFS yet.

During phase 2, the share will only move to the next step on `mainnet` when two conditions are met:

- **Supply**: enough independent replicas actually serve the immutable files
- **Quality**: the restoration of a Cardano database through IPFS is not slower, and does not fall back to the cloud storage more often, than expected for the current step.

The share steps back when one of these conditions is no longer met.

#### How to help?

Anyone can seed the immutable files of a Mithril network by running an **IPFS replica**, which follows the IPNS name of the network and serves its archives to the Mithril clients. Follow the [run an IPFS replica](https://mithril.network/doc/manual/operate/run-ipfs-replica) guide to set one up.

For any inquiries or assistance, contact the team on the [Discord channel](https://discord.gg/5kaErDKDRq).
