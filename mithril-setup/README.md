# Mithril Setup

## Documentation

:construction: This is a work in progress and unstable crate :construction:

:rocket: The documentation is available at [`Mithril Setup Node`](https://mithril.network/doc/manual/develop/nodes/mithril-setup)

:mag: The architecture of the node is explained [here](https://mithril.network/doc/mithril/mithril-network/setup)

## Set up a Mithril signer

The `signer` command guides the setup of a Mithril signer in the terminal.
It is unstable for now and needs the `--unstable` flag:

```bash
mithril-setup --unstable signer
```

The command prefills the configuration values of the signer, lets you review and edit them, then generates the setup script and shows the command to run it.

:construction: For now the values are hardcoded and the setup script is not generated.

### Review screen

The values are listed in a table:

- **Label**: name of the value
- **Value**: the value, ending with `…` when it is longer than the column
- **Origin**: `Discovered` (read on the machine), `Guessed` (deduced from other values) or `User` (entered by you)
- **Status**: `OK`, `Not set` (optional value left unset), `Missing` (required value not set) or `Invalid` (value with errors)

The bottom border of the table shows the position of the selected value, e.g. `3/16`.
The footer shows the description of the selected value, its errors and the keys available.

| Where        | Keys                                           | Action                                   |
| ------------ | ---------------------------------------------- | ---------------------------------------- |
| Table        | `↑`/`↓` or mouse wheel                         | Select a value                           |
| Table        | `Enter`                                        | Edit the selected value                  |
| Table        | `Ctrl+S`                                       | Go to the `Continue` button              |
| Table        | `Esc`                                          | Go to the `Abort` button                 |
| Edited value | `Enter`                                        | Save the value, an empty value unsets it |
| Edited value | `Esc`                                          | Cancel the edition                       |
| Edited value | `←`/`→`, `Home`/`End`                          | Move the cursor                          |
| Edited value | `Ctrl+←`/`Ctrl+→` (or with `Alt`)              | Move the cursor by word                  |
| Edited value | `Backspace`/`Delete`                           | Delete a character                       |
| Edited value | `Ctrl+Backspace`/`Ctrl+Delete` (or with `Alt`) | Delete a word                            |
| Edited value | Paste shortcut of the terminal                 | Paste a text, without its line breaks    |
| Buttons      | `←`/`→`                                        | Choose a button                          |
| Buttons      | `↑` or mouse wheel up                          | Go back to the table                     |
| Buttons      | `Enter`                                        | Press the button                         |
| Anywhere     | `Ctrl+C`                                       | Abort the setup                          |

`Abort` quits the setup without saving the values.
`Continue` checks the values.
When some values are in error, a popup lists them instead of going to the next step:

| Keys                   | Action                               |
| ---------------------- | ------------------------------------ |
| `↑`/`↓` or mouse wheel | Choose a value                       |
| `Enter`                | Close the popup and select the value |
| `Esc`                  | Close the popup, back on `Continue`  |

### Result screen

When the values are valid, the setup script is generated and the result screen shows the command to run to finish the setup.
`Exit` (`Enter`, `Esc` or `Ctrl+C`) closes the screen and prints the command in the terminal.

When the script can't be generated, the command ends with the error.

### Generated files

:construction: The files are not written yet, the result screen shows a placeholder command.

The setup generates the files installing the Mithril signer and the DMQ node of the block producer as systemd services, as described for the production deployment in the [signer node guide](https://mithril.network/doc/manual/operate/run-signer-node):

| File                      | Content                                                                                  |
| ------------------------- | ---------------------------------------------------------------------------------------- |
| `mithril-signer.env`      | Settings of the signer, installed as the environment file of its service                 |
| `config-bp.json`          | Configuration of the DMQ node                                                            |
| `topology-bp.json`        | Topology of the DMQ node, with the DMQ node of the relay as its only peer                |
| `dmq-node-setup.sh`       | Script installing the DMQ node as the `dmq-bp` service, then checking that it runs       |
| `mithril-signer-setup.sh` | Script installing the signer as the `mithril-signer` service, then checking that it runs |

Check the files, then run the scripts from their directory, the DMQ node first:

```bash
./dmq-node-setup.sh --config-file ./config-bp.json --topology-file ./topology-bp.json
./mithril-signer-setup.sh --env-file ./mithril-signer.env
```

Run them as a user allowed to use `sudo`, not as root: each command needing root is printed, then run with `sudo`.
Each script:

- checks the prerequisites: the commands it uses, the user of the services, the files and sockets of the Cardano node, and that its service is not installed yet
- downloads the binary: the signer with `mithril-install.sh`, the DMQ node from its GitHub release with a checksum verification
- installs the binary and the files in `/opt/mithril` or `/opt/dmq`, with the stores directory of the signer or the socket directory of the DMQ node owned by the user of the services
- installs, starts and enables the service
- waits 15 seconds, then checks that the service is still running without restart, and prints its last logs otherwise.

The values not reviewed in the setup yet take a default value:

| Value                                           | Default                                                         |
| ----------------------------------------------- | --------------------------------------------------------------- |
| User of the services                            | `cardano`                                                       |
| `CARDANO_CLI_PATH` of the signer                | `cardano-cli`                                                   |
| Signer distribution                             | `latest`                                                        |
| DMQ node version                                | `dmq-minimum-version` of the Cardano network in `networks.json` |
| DMQ node socket                                 | `/dmq/ipc/node.socket`                                          |
| Shelley genesis file                            | `/cardano/config/shelley-genesis.json`                          |
| Address and port of the block producer DMQ node | `192.168.1.60` and `6161`                                       |
| Internal address and port of the relay DMQ node | `192.168.1.30` and `6161`                                       |

The result screen also lists the steps left on the Cardano relay machine: the Mithril relay, the DMQ node of the relay, the firewall and the declaration of the relay DMQ node as a ledger peer (CIP-155).
