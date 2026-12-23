---
sidebar_position: 1
---

import DocCardList from "@theme/DocCardList";
import LegacyAnchorRedirect from "@site/src/components/LegacyAnchorRedirect";

# Run a Mithril signer node

{/* Sections of the former single page linked by the blog posts */}

<LegacyAnchorRedirect anchors={{ "set-up-the-service": "setup#set-up-the-service", "set-up-the-dmq-node-beta": "setup#set-up-the-dmq-node-beta" }} />

This section guides you through running a Mithril signer beside your Cardano stake pool.
Read how the Mithril signer is deployed and how it uses your keys, then follow the pages listed in [Set up your Mithril signer](#set-up-your-mithril-signer).

:::tip

For more information about the **Mithril protocol**, see the [About Mithril](../../../mithril/intro.md) section.

:::

## Mithril signer deployment model

:::info

In this guide, you will learn how to set up a **Mithril signer** within the stake pool operator (SPO) infrastructure, both on Cardano `mainnet` and `testnet` environments:

- On `mainnet`, you **must** run the **production** deployment where the **Mithril signer** runs on the **Cardano block producer** machine and the **Mithril relay** runs on the **Cardano relay** machine. **Note** that you can also run the **production** deployment on `testnet`.
- You can also run **naive** deployment, where the **Mithril signer** runs on the **Cardano relay** machine. This is possible in the testnet environment only, and does not require setting up a **Mithril relay**.

:::

:::info

In the current setup, you don't need to install a Mithril aggregator.

:::

:::caution

The **production** deployment model is currently in beta.

:::

Below is the schema of the **production** deployment on mainnet:
[![Production Mithril Signer Deployment Model](../images/signer-deployment-production.jpg)](../images/signer-deployment-production.jpg)

and the schema of the **naive** deployment specifically for `testnets`:
[![Naive Mithril Signer Deployment Model](../images/signer-deployment-naive.jpg)](../images/signer-deployment-naive.jpg)

The pages to follow depend on the deployment:

| Deployment                               | **Cardano block producer** machine                 | **Cardano relay** machine                                                      |
| ---------------------------------------- | -------------------------------------------------- | ------------------------------------------------------------------------------ |
| **Production** (`mainnet` and `testnet`) | [**Set up the Mithril signer node →**](./setup.md) | [**Set up the Mithril relay node →**](./relay-node.md)                         |
| **Naive** (`testnet` only)               | Nothing to set up                                  | [**Set up the Mithril signer node (Expert setup) →**](./setup.md#expert-setup) |

In both deployments, check your Mithril signer with the [Verify the Mithril signer deployment](./verify.md) page.

:::danger

On `mainnet`, you must **never** copy the `KES secret key` from the **Cardano block producer** machine!

:::

## Mithril keys certification

The **Mithril signer** uses your Cardano `operational certificate` and `KES secret key` files, which enable:

- Automatic computation of the `PoolId`
- Verification of your `PoolId` ownership and the associated stake used by the Mithril protocol
- Verification of your Mithril `signer secret key` ownership, which allows you to participate in the multi-signature process for certificate production on the Mithril network.

## Set up your Mithril signer

Find the page for what you want to do:

<div className="goal-table">

| Quick setup                                   | Advanced setup                                  | Relay setup (production)                    | Resource usage                    | Deployment check                  | Upgrades and changes                                    |
| --------------------------------------------- | ----------------------------------------------- | ------------------------------------------- | --------------------------------- | --------------------------------- | ------------------------------------------------------- |
| [**Command guide →**](./setup.md#quick-setup) | [**Expert section →**](./setup.md#expert-setup) | [**Mithril relay node →**](./relay-node.md) | [**Footprint →**](./footprint.md) | [**Verification →**](./verify.md) | [**Operate the nodes →**](./setup.md#operate-the-nodes) |

</div>

<DocCardList />
