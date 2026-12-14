---
title: Transition to dual genesis keys for the SNARK certificates
authors:
  - name: Mithril Team
tags: [genesis, snark, certificate, client, unstable, distribution, 2650]
---

### Transition to dual genesis keys for the SNARK certificates

The Mithril networks now publish a **dual genesis verification key**, next to their current genesis verification key. This post explains what it is, and what it changes for the users of the Mithril networks.

:::info

There is **nothing to do at the moment**: the current genesis verification key of each network is still published at the same URL and still validates its certificate chain.

:::

#### What is a dual genesis key?

The certificate chain of a Mithril network starts with a **genesis certificate**, signed with the genesis key of the network. A client trusts a certificate chain because it verifies this signature with the genesis verification key.

The current genesis key is an Ed25519 key, which is costly to verify inside a SNARK circuit. The dual genesis key pairs it with a second key:

| Key         | Used for                                                               |
| ----------- | ---------------------------------------------------------------------- |
| **Ed25519** | The genesis signature verified by the clients today                    |
| **Schnorr** | A SNARK-friendly genesis signature, verified inside the SNARK circuits |

The Ed25519 half of the dual key is the current genesis key of the network: only the Schnorr half is new.

#### Why is it needed?

The upcoming SNARK certificates prove a whole certificate chain with a single recursive proof, which includes the verification of the genesis signature. From the Mithril era that activates them, the genesis certificate of a network carries both signatures, and they are verified with the dual genesis verification key.

#### Where are the keys published?

The dual genesis verification key of each network is published in a new `genesis-dual.vkey` file, next to the existing `genesis.vkey` file:

| Network               | Dual genesis verification key                                                                                                                        |
| --------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| `release-mainnet`     | [`genesis-dual.vkey`](https://raw.githubusercontent.com/IntersectMBO/mithril/main/mithril-infra/configuration/release-mainnet/genesis-dual.vkey)     |
| `release-preprod`     | [`genesis-dual.vkey`](https://raw.githubusercontent.com/IntersectMBO/mithril/main/mithril-infra/configuration/release-preprod/genesis-dual.vkey)     |
| `pre-release-preview` | [`genesis-dual.vkey`](https://raw.githubusercontent.com/IntersectMBO/mithril/main/mithril-infra/configuration/pre-release-preview/genesis-dual.vkey) |
| `testing-preview`     | [`genesis-dual.vkey`](https://raw.githubusercontent.com/IntersectMBO/mithril/main/mithril-infra/configuration/testing-preview/genesis-dual.vkey)     |

They are also referenced in the [`networks.json`](https://github.com/IntersectMBO/mithril/blob/main/networks.json) file of the repository.

#### What does it change?

- **Now**: nothing changes. The `genesis.vkey` file stays at its current URL, as the clients already released cannot read a dual genesis verification key
- **Mithril nodes and clients of this distribution**: they accept both a current and a dual genesis verification key, and detect which one they are given
- **When the SNARK certificates are activated on a network**: the nodes and clients of this network will need its dual genesis verification key. The activation will be announced ahead of time, with the instructions to follow.

For any inquiries or assistance, contact the team on the [Discord channel](https://discord.gg/5kaErDKDRq).
