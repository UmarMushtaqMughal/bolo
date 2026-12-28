# Bolo بولو

Hold one key, speak Roman Urdu or English, let go. The text appears where your cursor is, in any app.

Bolo is a desktop app written in Rust. Speech recognition, punctuation, rewriting and meeting notes
all run on your own computer. No account, no subscription, no internet needed after the setup.

![Bolo's window](docs/images/dictate.jpg)

While you hold the key, a glowing orb drops from the top of the screen, right below the camera:

![The orb while listening, speaking, writing and when something is wrong](docs/images/orb.jpg)

## Install on Windows 10 or 11

Open PowerShell and run:

```powershell
irm https://raw.githubusercontent.com/therajpoots/bolo/main/install.ps1 | iex
```

It installs the program for your user, chooses models for your hardware, downloads them once (about
2 GB) and starts Bolo. No administrator rights are needed. The program is not signed yet, so Windows
SmartScreen may ask once.

**For work**, use only models whose licence allows it (the default speech model is for personal and
non-commercial use):

```powershell
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/therajpoots/bolo/main/install.ps1))) -Commercial
```

From a copy of this repository: `.\install.ps1 -FromSource`. Remove it with `.\install.ps1 -Uninstall`.
[macOS and Linux](#macos-and-linux) can be built from source, but are not tested on real desktops yet.

You need a 64-bit Intel or AMD processor and 8 GB of memory. A graphics card with 4 GB makes it
several times faster; without one, expect several seconds per sentence.

## Use it

1. Click into any text field.
2. Hold **Right Ctrl**. The orb appears.
3. Speak, then let go.

A tap does nothing, so the key keeps working in shortcuts. To choose another key, click it in Bolo's
window and press the one you want: any Ctrl, Alt or right Shift, Caps Lock, a function key, or a
combination. *Esc* cancels. Closing the window leaves Bolo in the notification area; quit it there.

### Modes

| Mode | You say | You get |
|---|---|---|
| **Raw** | anything | your exact words, no language model |
| **Clean** (default) | um kal subah 10 baje client ke sath meeting hai to to laptop saath le aana | Kal subah 10 baje client ke sath meeting hai, to laptop saath le aana. |
| **Email**, **Slack / chat** | rough notes | a short message in the language you spoke |
| **Commit / PR note** | user table mein email column pe index add kiya query bohat slow thi | Add index to email column in user table to improve query performance |
| **Markdown** | spoken notes | headings, lists, code |
| **To English** | mujhe lagta hai hum ne galat server pe deploy kar diya hai foran rollback karo | I think we deployed it on the wrong server, please rollback immediately. |
| **Edit selection** | "is ko thora short kar do" | the selected text, changed |

Switch with *Ctrl+Shift+M*. Every prompt and example can be edited, and you can add your own modes and
tie them to apps. *Words* holds names to spell your way and replacements such as `pg` → `PostgreSQL`.

In *Clean* and *Slack / chat*, every word stays yours: Bolo takes over punctuation, capitals and
spelling from the language model and puts everything else back as you said it. The other modes may
change the wording, but not lose or invent a number or a "not". If the model is missing, too slow or
fails these checks, Bolo inserts your exact words and says why.

### Files and meetings

Drop audio or video files, including WhatsApp voice notes, on the *Files* page. *Meetings* records your
microphone and what the computer plays, without a bot in the call, then writes a transcript, a
summary and action items. Export as text, Markdown, subtitles or JSON. Everything is searchable in
*History*.

![Notes of a meeting](docs/images/meeting.jpg)

## Permissions

**Windows**

1. *Settings → Privacy & security → Microphone*: turn on **Microphone access**, **Let apps access your
   microphone** and, at the bottom, **Let desktop apps access your microphone**.
2. If Bolo hears only silence, press the microphone mute key on your keyboard and check *Settings →
   System → Sound → Input*.
3. Other apps need no permission. The exception is programs that run as administrator, such as Task
   Manager: while one of them is in front, Windows hides the key from Bolo. Bolo tells you when that
   happens. To dictate there, press *Settings → Permissions → Restart as administrator*.

**macOS**: *System Settings → Privacy & Security* → allow Bolo under **Microphone** and
**Accessibility** (for pasting), and under **Screen & System Audio Recording** for the other side of
meetings (macOS 14.6 or later).

**Linux**: use an X11 session. Wayland does not let apps listen for a key or type into other windows.
Your user must be able to record from PulseAudio or PipeWire.

`bolo-cli doctor` checks all of this and says what to do.

## Privacy

Bolo closes its own network. On Windows the system itself enforces that for Bolo and all its helper
processes; it opens only while you download a model, or if you allow a language model on your local
network. *Settings → Privacy* shows every connection. Details and how to check it yourself:
[docs/PRIVACY.md](docs/PRIVACY.md).

## Command line

```
bolo-cli setup [--commercial]                  download what this computer needs
bolo-cli doctor                                check hardware, permissions, models
bolo-cli transcribe talk.mp4 --format srt,md   transcribe files
bolo-cli rewrite --mode email "sara ko likho ke invoice attached hai"
bolo-cli models                                list, --install, --remove, --verify
bolo-cli smoke                                 test the real microphone, models and insertion
```

`smoke` runs seven tests: `mic`, `speech` (offline), `fallback` (Ollama not reachable), `insert`,
`dictation` (key to inserted text), `meeting` and `privacy`. The insertion tests open a small window
and use the keyboard for a few seconds.

Settings are one JSON file, described by [config/bolo.schema.json](config/bolo.schema.json). To use
[Ollama](https://ollama.com) or your own llama.cpp server instead of the built-in one, choose it under
*Settings → Rewriting*.

## Build it

```
cargo build --release --workspace
cargo test --workspace
```

Rust 1.95 or newer. On Windows with the GNU toolchain, run `. .\scripts\env.ps1` first.

```
crates/bolo-core      settings, modes, guard against invented text, history, downloads
crates/bolo-audio     microphone, system sound, file decoding
crates/bolo-engine    speech engine and its worker process
crates/bolo-platform  everything that differs between Windows, macOS and Linux
crates/bolo-runtime   dictation, language service, file queue, meetings
crates/bolo-app       the desktop app
crates/bolo-cli       the command line and smoke tests
ui/                   the pages, plain HTML, CSS and JavaScript
```

How it works and why: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). Measurements:
[docs/BENCHMARKS.md](docs/BENCHMARKS.md).

### macOS and Linux

```sh
curl -fsSL https://raw.githubusercontent.com/therajpoots/bolo/main/install.sh | sh
```

builds from source on Apple Silicon and x86-64 Linux with X11. The key is **F9** there. Both are
compiled and unit-tested automatically, but nobody has used them for daily work yet.

## Known limits

- Roman Urdu has no fixed spelling. The model writes the common Pakistani one; add names it gets
  wrong to *Words*.
- The language model is small. Read translations and meeting notes before you send them; *parson*
  ("the day after tomorrow" or "the day before yesterday"), for example, sometimes comes out wrong.
- The default speech model may not be used commercially. See [docs/LICENCES.md](docs/LICENCES.md).

## Licence

[MIT](LICENSE). Models and engines have [their own terms](docs/LICENCES.md).
