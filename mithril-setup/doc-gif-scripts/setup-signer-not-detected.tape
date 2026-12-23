# Records the warning of `mithril-setup signer` when no Cardano node runs on the machine
Set Shell bash
Set FontSize 16
Set Width 1400
Set Height 980
Set TypingSpeed 50ms

Hide
Type "/doc-gif-scripts/fake-node/prepare-block-producer.sh --without-node && su - cardano" Enter
Sleep 1s
Type "export PS1='$ ' && clear" Enter
Sleep 500ms
Show

Type "./mithril-setup --unstable signer" Sleep 500ms Enter
Sleep 2.5s
Screenshot mithril-setup-signer-not-detected.png
Sleep 500ms
