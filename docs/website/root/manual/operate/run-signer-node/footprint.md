---
sidebar_position: 1
---

# Mithril signer footprint

The **Mithril signer** has been designed to have the lowest possible footprint in terms of CPU, memory, disk I/O, and storage.
Thus, there are no additional requirements for the recommended hardware to run a Cardano stake pool, as detailed in this [guide](https://developers.cardano.org/docs/operate-a-stake-pool/hardware-requirements).

:::info

Here are some figures about the Mithril signer node running on Cardano `mainnet`:

- It is **idle** most of the time with a very low **CPU** usage of less than `5%`
- It uses less than `175 MB` of **resident memory**
- It sends a **new signature** to the aggregator roughly every `10 minutes` and a **new registration** every `5 days` (`<1 MB` per day)
- When launched for the **first time**, a **pre-loading** phase occurs, during which the Cardano blocks and transactions are imported with a spike of `50-70%` CPU on one core for `~11 hours`
- When signing for the **first time**, the Cardano database digest cache needs to be built with a spike of `50-70%` CPU on one core for `~1 hour`
- Also, the full Cardano database files will be **read from disk once** during this cache building process
- Only **stake distributions**, **Mithril keys**, and some **cache** (for the **Cardano database** and **Cardano blocks and transactions**) are stored on the disk (`<300 MB`).

:::

## Cardano blocks and transactions certification footprint

Here is a detailed view of the Cardano blocks and transactions signature's impact (the most resource-intensive part of Mithril) on the SPO infrastructure on the `mainnet`:

### CPU

[![Cardano blocks and transactions signer CPU](../images/cardano-block-transaction-signer-cpu.png)](../images/cardano-block-transaction-signer-cpu.png)

### Memory

[![Cardano blocks and transactions signer memory](../images/cardano-block-transaction-signer-res-memory.png)](../images/cardano-block-transaction-signer-res-memory.png)

### Disk

[![Cardano blocks and transactions signer disk](../images/cardano-block-transaction-signer-disk-usage.png)](../images/cardano-block-transaction-signer-disk-usage.png)
