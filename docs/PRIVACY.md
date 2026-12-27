# Privacy

Everything happens on your computer: speech, rewriting, meeting notes, history. There is no account,
no telemetry, no crash report and no update check.

## What can use the network

| What | When | Where |
|---|---|---|
| Downloading models and engines | only when you press Download or run `bolo-cli setup` | `huggingface.co` and `github.com` and their download servers |
| Your own Ollama or llama.cpp server | only if you choose it | this computer; the local network only after *Settings → Allow local network* |

Nothing else, and three independent locks enforce it.

1. **Bolo's own code.** Every connection goes through `crates/bolo-core/src/net.rs`, which decides by
   the address that is really connected to, after name resolution and redirects. Public addresses are
   refused even if a local name points to them. Downloads are pinned to one revision and checked
   against SHA-256.
2. **Windows.** Bolo, its engines and the browser engine that draws the window all run in a job object
   whose outgoing traffic to other computers is limited to one byte per second, which is not enough
   for a single packet. It opens only while you download something or allow the local network, and
   then only for the app itself. No administrator rights are needed.
3. **The browser engine.** WebView2 likes to talk to Microsoft on its own, including with the account
   Windows is signed in with. Those parts are switched off, and the pages may load nothing from
   outside.

On macOS and Linux the first and third lock apply, not the second.

One thing is outside Bolo's control: *names* are looked up by Windows' own DNS service, so a lookup
could still happen where a connection cannot.

## Check it yourself

- *Settings → Privacy* shows the connections of Bolo and all its helpers right now.
- `bolo-cli smoke privacy` runs both models, lists every socket and tries a real connection to the
  internet, which must fail.
- Pull the network cable. Nothing changes.

## What is stored

All of it is in one folder (*Settings → Open the data folder*, usually `%LOCALAPPDATA%\Bolo`):

| File | Content |
|---|---|
| `history.db` | Dictations, transcripts and notes. Can be switched off, deleted, or cleared after some days. |
| `config.json` | Settings, modes and words |
| `recordings` | Meetings, until you delete them or switch off *Keep the recordings*. Dictations are not kept unless you ask for it. If recognition fails, the audio is saved here so nothing is lost. |
| `models`, `engines` | Downloads |
| `logs` | Messages of the language engine about loading and speed, not your text |

While text is pasted it is on the clipboard for a third of a second. It is marked so that Windows
does not put it in the clipboard history or sync it to other devices.

## The keyboard

To notice one held key such as Right Ctrl, Bolo has to use a Windows keyboard hook. It compares key
codes with that one key and keeps nothing. With a combination or a function key there is no hook at
all: Windows itself reports only that shortcut.

## Recording other people

Meetings record everything your computer plays. Tell the others, and check the law where you live.
