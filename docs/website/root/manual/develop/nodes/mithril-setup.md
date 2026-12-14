---
sidebar_position: 6
---

import Tabs from '@theme/Tabs';
import TabItem from '@theme/TabItem';

import CompiledBinaries from '../../../compiled-binaries.mdx'

# Mithril setup node

:::info

🚧 **Work in progress** 🚧
Mithril setup helps users configure a Mithril environment (currently only `mithril-signer`)

:::

## Resources

|       Node        |                                   Source repository                                    | Rust documentation | Docker packages |
| :---------------: | :------------------------------------------------------------------------------------: | :----------------: | :-------------: |
| **Mithril setup** | [:arrow_upper_right:](https://github.com/IntersectMBO/mithril/tree/main/mithril-setup) |         -          |        -        |

## Prerequisites

<Tabs groupId="system" queryString>
<TabItem value="linux-mac" label="Linux / Mac">
- Install the latest stable version of the [correctly configured](https://www.rust-lang.org/learn/get-started) Rust
  toolchain

- Install build tools `build-essential` and `m4`; for example, on Ubuntu/Debian/Mint, run `sudo apt install build-essential m4`

- Install OpenSSL development libraries; for example, on Ubuntu/Debian/Mint, run `apt install libssl-dev`.
</TabItem>

</Tabs>

## Download the source file

Download the source file from GitHub (HTTPS):

```bash
git clone https://github.com/IntersectMBO/mithril.git
```

Or (SSH):

```bash
git clone git@github.com:IntersectMBO/mithril.git
```

Switch to the desired branch/tag:

```bash
# Replace **YOUR_BUILD_BRANCH_OR_TAG** with the appropriate branch or tag name
# Please refer to the [**Network configurations**](http://mithril.network/manual/getting-started/network-configurations) section of the user manual
git checkout **YOUR_BUILD_BRANCH_OR_TAG**
```

Change the directory:

<Tabs groupId="system" queryString>
  <TabItem value="linux-mac" label="Linux / Mac">
  ```bash
  cd mithril/mithril-setup
  ```
  </TabItem>
  <TabItem value="windows" label="Windows">
  ```powershell
  cd mithril\mithril-setup
  ```
  </TabItem>
</Tabs>

## Development testing and building

Run tests:

<Tabs groupId="system" queryString>
  <TabItem value="linux-mac" label="Linux / Mac">
  ```bash
  make test
  ```
  </TabItem>
  <TabItem value="windows" label="Windows">
  ```powershell
  cargo test
  ```
  </TabItem>
</Tabs>

Create the help menu:

<Tabs groupId="system" queryString>
  <TabItem value="linux-mac" label="Linux / Mac">
  ```bash
  make help
  ```
  </TabItem>
  <TabItem value="windows" label="Windows">
  ```powershell
  cargo run -- -h
  ```
  </TabItem>
</Tabs>

Generate the Rust documentation:

<Tabs groupId="system" queryString>
  <TabItem value="linux-mac" label="Linux / Mac">
  ```bash
  make doc
  ```
  </TabItem>
  <TabItem value="windows" label="Windows">
  ```powershell
  cargo doc --no-deps --open
  ```
  </TabItem>
</Tabs>

Run in debug mode with the default configuration:

<Tabs groupId="system" queryString>
  <TabItem value="linux-mac" label="Linux / Mac">
  ```bash
  make debug
  ```
  </TabItem>
  <TabItem value="windows" label="Windows">
  ```powershell
  cargo run
  ```
  </TabItem>
</Tabs>

## Building for release and running the binary

Build and run in release mode with the default configuration:

<Tabs groupId="system" queryString>
  <TabItem value="linux-mac" label="Linux / Mac">
  ```bash
  make run
  ```
  </TabItem>
</Tabs>

Or, build only in release mode:

<Tabs groupId="system" queryString>
  <TabItem value="linux-mac" label="Linux / Mac">
  ```bash
  make build
  ```
  </TabItem>
</Tabs>

Display the help menu:

<Tabs groupId="system" queryString>
  <TabItem value="linux-mac" label="Linux / Mac">
  ```bash
  ./mithril-setup --help
  ```
  </TabItem>
</Tabs>

You should see:

```bash
This program helps setting up Mithril environments.

Usage: mithril-setup [OPTIONS] <COMMAND>

Commands:
  signer  Set up a Mithril signer
  help    Print this message or the help of the given subcommand(s)

Options:
      --run-mode <RUN_MODE>      Run Mode [env: RUN_MODE=] [default: dev]
  -v, --verbose...               Verbosity level (-v=warning, -vv=info, -vvv=debug, -vvvv=trace)
      --json                     Enable JSON output for command results
      --log-format-json          Enable JSON output for logs displayed according to verbosity level
      --log-output <LOG_OUTPUT>  Redirect the logs to a file
      --unstable                 Enable unstable commands
  -h, --help                     Print help
  -V, --version                  Print version
```

Run in release mode with the default configuration:

<Tabs groupId="system" queryString>
  <TabItem value="linux-mac" label="Linux / Mac">
  ```bash
  ./mithril-setup signer --unstable
  ```
  </TabItem>
</Tabs>

Run in release mode with a specific mode:

<Tabs groupId="system" queryString>
  <TabItem value="linux-mac" label="Linux / Mac">
  ```bash
  ./mithril-setup signer --unstable --run-mode preview
  ```
  </TabItem>
</Tabs>

:::tip

If you wish to delve deeper and access several levels of logs from the Mithril setup, use the following:

- Add `-v` for some logs (WARN)
- Add `-vv` for more logs (INFO)
- Add `-vvv` for even more logs (DEBUG)
- Add `-vvvv` for all logs (TRACE).

:::

## Setting up the Mithril signer

Run the signer setup with:

<Tabs groupId="system" queryString>
  <TabItem value="linux-mac" label="Linux / Mac">
  ```bash
  make run
  ```
  </TabItem>
</Tabs>

Or, with the binary already built:

<Tabs groupId="system" queryString>
  <TabItem value="linux-mac" label="Linux / Mac">
  ```bash
  ./mithril-setup signer --unstable
  ```
  </TabItem>
</Tabs>

The setup:

1. Discovers the Cardano nodes running locally and reads the configuration of the block producer node.
2. Fills in the Mithril values from the targeted Cardano network (aggregator endpoint, era reader, run interval, etc.).
3. Opens a table with all the pre-filled values, for you to review:
   - Select a value with the `↑`/`↓` arrow keys.
   - Press `Enter` to edit it, then `Enter` again to save it, or `Esc` to cancel. Saving an empty value unsets it.
   - Move to the `Continue` button (or press `Ctrl+S`) and press `Enter` to generate the setup.
   - Press `Esc` to move to the `Abort` button, or `Ctrl+C` to abort at any time.
4. 🚧 **Work in progress** 🚧 Displays the command to run the Mithril signer.

:::info

Rows flagged as `Missing` must be filled in before the setup can be generated.

Some values must follow a format, such as a number, a URL or a JSON object. A value that does not is flagged as `Invalid`, and the reason is shown in the footer of the table.

:::

:::warning

The discovery of the Cardano node fails if:

- no Cardano node is running
- no block producer, or several block producers, are running: run only one of them
- the block producer uses a configuration not handled by Mithril yet, such as a KES agent, a bulk credentials file or a non-producing node

The reason is then shown in a popup, and the table opens with the values that could not be discovered left for you to fill in.

:::

## Download the pre-built binary

<Tabs groupId="system" queryString>
  <TabItem value="linux-mac" label="Linux / Mac">
  <CompiledBinaries  node="mithril-setup"/>
  </TabItem>
  <TabItem value="windows" label="Windows">
  :::info
  Each distribution (pre-)release comes with pre-compiled binaries ready to use.
  You can download them from the distribution (pre-)release distribution page on GitHub that depends on the Mithril network you
  are targeting.
  :::
  </TabItem>
</Tabs>
