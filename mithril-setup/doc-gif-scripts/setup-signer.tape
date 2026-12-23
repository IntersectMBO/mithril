# Records the review of the values and the result screen of `mithril-setup signer`
# on a fake Cardano block producer (see fake-node/prepare-block-producer.sh)
Output mithril-setup-signer.gif
Set Shell bash
Set FontSize 16
Set Width 1400
Set Height 980
Set TypingSpeed 50ms

Hide
Type "/doc-gif-scripts/fake-node/prepare-block-producer.sh && su - cardano" Enter
Sleep 1s
Type "export PS1='$ ' && clear" Enter
Sleep 500ms
Show

Type "./mithril-setup --unstable signer" Sleep 500ms Enter
Sleep 2.5s
Screenshot mithril-setup-signer-review.png
Down@250ms 10
Sleep 1s
Enter
Sleep 500ms
Type@60ms "http://192.168.1.50:3132"
Sleep 1s
Enter
Sleep 1.5s
Ctrl+S
Sleep 1s
Enter
Sleep 1s
Screenshot mithril-setup-signer-result.png
Sleep 2s
