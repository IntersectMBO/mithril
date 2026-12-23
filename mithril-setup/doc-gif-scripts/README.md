# Recordings of the `mithril-setup signer` command

The [VHS](https://github.com/charmbracelet/vhs) tapes of this folder record the GIF and the screenshots of the `mithril-setup signer` command shown in the [Set up the Mithril signer node](../../docs/website/root/manual/operate/run-signer-node/setup.md) page of the documentation.

| Tape                             | Recordings                                                                                          |
| -------------------------------- | --------------------------------------------------------------------------------------------------- |
| `setup-signer.tape`              | `mithril-setup-signer.gif`, `mithril-setup-signer-review.png` and `mithril-setup-signer-result.png` |
| `setup-signer-not-detected.tape` | `mithril-setup-signer-not-detected.png`                                                             |

The tapes run in the VHS Docker image, on a fake Cardano block producer:

- `fake-node/fake-cardano-node.c` is a program that only waits: it runs as `cardano-node`, so that `mithril-setup` discovers its command line
- `fake-node/prepare-block-producer.sh` creates the `cardano` user and the files of the node under `/cardano` (configuration, dummy keys and socket), then starts the fake node as the `cardano` user (with `--without-node`, the node is not started)
- `fake-node/config/` holds the configuration of the node on the `preview` network, with two relays in its topology.

## Record the tapes

1. Go to the `mithril-setup` folder of the repository:

   ```bash
   cd mithril-setup
   ```

2. Build `mithril-setup` and the fake Cardano node (`gcc` needs the static C library, from the `build-essential` package on Debian and Ubuntu):

   ```bash
   cargo build
   gcc -static -O2 -o doc-gif-scripts/fake-node/cardano-node doc-gif-scripts/fake-node/fake-cardano-node.c
   ```

3. Run each tape, the recordings are written in the `doc-gif-scripts/out` folder:

   ```bash
   mkdir -p doc-gif-scripts/out
   for tape in setup-signer setup-signer-not-detected; do
     docker run --rm -w /out \
       -v "$PWD/doc-gif-scripts:/doc-gif-scripts:ro" \
       -v "$(realpath ../target/debug/mithril-setup):/mithril-setup/mithril-setup:ro" \
       -v "$PWD/doc-gif-scripts/out:/out" \
       ghcr.io/charmbracelet/vhs:latest "/doc-gif-scripts/$tape.tape"
   done
   ```

4. Give the recordings, written by `root`, back to your user:

   ```bash
   docker run --rm -v "$PWD/doc-gif-scripts/out:/out" \
     --entrypoint chown ghcr.io/charmbracelet/vhs:latest -R "$(id -u):$(id -g)" /out
   ```

5. Check the recordings, then copy them to the images folder of the documentation:

   ```bash
   cp doc-gif-scripts/out/* ../docs/website/root/manual/operate/images/
   ```
