---
sidebar_position: 4
---

# Verify the Mithril signer deployment

:::tip
There is a delay of `2` epochs between the signer node's registration and its ability to generate individual signatures. This delay is further explained in the [Mithril certificate chain in depth](https://mithril.network/doc/mithril/mithril-protocol/certificates) documentation.

Once this delay has passed, you should be able to observe your `PoolId` listed in some of the certificates accessible on the [`Mithril explorer`](https://mithril.network/explorer).
:::

## Verify your signer is registered

After installing the Mithril signer, you can verify that your node is registered.

First, download the script into the desired directory:

```bash
wget https://mithril.network/doc/scripts/verify_signer_registration.sh
```

Finally, execute the script:

```bash
PARTY_ID=**YOUR_PARTY_ID** AGGREGATOR_ENDPOINT=**YOUR_AGGREGATOR_ENDPOINT** bash verify_signer_registration.sh
```

:::tip

Here is an example command:

```bash
PARTY_ID=pool1hp72sauk0g0yqm4dzllz0pz6j93gewhllkzphn4hykkfmne43y AGGREGATOR_ENDPOINT=https://aggregator.release-mainnet.api.mithril.network/aggregator bash verify_signer_registration.sh
```

:::

If your signer is registered, you should see this message:

```bash
>> Congrats, your signer node is registered!
```

Otherwise, you should see this error message:

```bash
>> Oops, your signer node is not registered. Party ID not found among the signers registered at epoch 430.
```

## Verify your signer contributes with individual signatures

After waiting for two epochs, you will be able to verify that your signer is contributing with individual signatures.

First, download the script into the desired directory:

```bash
wget https://mithril.network/doc/scripts/verify_signer_signature.sh
```

Finally, execute the script:

```bash
PARTY_ID=**YOUR_PARTY_ID** AGGREGATOR_ENDPOINT=**YOUR_AGGREGATOR_ENDPOINT** bash verify_signer_signature.sh
```

:::tip

Here is an example of the aforementioned command created with the example set for `release-mainnet`:

```bash
PARTY_ID=pool1hp72sauk0g0yqm4dzllz0pz6j93gewhllkzphn4hykkfmne43y AGGREGATOR_ENDPOINT=https://aggregator.release-mainnet.api.mithril.network/aggregator bash verify_signer_signature.sh
```

:::

If your signer is contributing, you should see this message:

```bash
>> Congrats, you have signed this certificate: https://aggregator.release-mainnet.api.mithril.network/aggregator/certificate/el3p289b03a223244285b2ls10839846ae7a69f1e8362824a383f376f93f723f !
```

Otherwise, you should see this error message:

```bash
>> Oops, your party id was not found in the last 20 certificates. Please try again later.
```
