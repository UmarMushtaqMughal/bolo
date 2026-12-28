# How Bolo is built

Bolo is one Rust workspace that produces two programs: `bolo` (the desktop app) and `bolo-cli` (the
same features without a window, plus diagnostics).

## Processes

```
bolo                     window, tray, shortcut, overlay, dictation, history
├── bolo --speech-worker     live dictation          (transcribe.cpp, GPU or CPU)
├── bolo --speech-worker     files and meetings      (low priority, only while needed)
├── llama-server             rewriting and notes     (llama.cpp, own port and key, 127.0.0.1)
└── WebView2 / WKWebView     draws the window, the bar or the orb   (only while there is one)
```

Speech recognition and the language model never run inside the app itself. If a model crashes or
runs out of memory, the app survives, says so and tries again on the CPU. Unloading a model means
ending its process, which returns every byte.

Files and meetings use their own worker at low priority and pause while you dictate, so a two-hour
recording never delays a sentence.

## One dictation

1. The key goes down. After 160 ms it counts as *held*; a tap or a key combination never opens the
   microphone. If the microphone is still open from the last dictation, sound is kept from the very
   first moment.
2. The bar, the orb or the mini appears at the top of the screen. Audio goes to the speech worker every
   100 ms, where a small voice detector marks speech.
3. In every pause the worker transcribes ahead ("draft"). If nothing more is said, the draft is
   already the answer when the key is released. Long speech is finalised at pauses on the way.
4. Key up: the last piece is transcribed.
5. Unless the mode is Raw, the text goes to the language model. The reply is compared with what was
   said (see below). Model missing, slow or wrong: the exact words are used.
6. The text is pasted at the cursor and the clipboard is put back.
7. The result is stored in SQLite.

One thread owns the state of a dictation and reacts to messages, so there are no locks to get wrong.

### Quiet inputs and meetings

`bolo-audio::boost` tracks the louder syllables of speech above a rolling noise floor. It targets
−20 dBFS, leaves normally levelled speech alone, limits software gain to 30 dB and rounds off
peaks. A short buffer lets the first dictation use the measured gain too. The optional Windows
endpoint adjustment in `bolo-runtime::boost` is separate: it never unmutes an input, applies only
to dictation, and remembers the previous setting for restoration. The microphone test and
meeting recorder use software gain only.

The meeting recorder stores separate WAV tracks and, beside them, a small `about.json` with the
title and marks. Completion writes the segments and marks into SQLite. Live waveforms reflect
levels; the final speaker strip is calculated from transcript times. For playback, the main
window requests byte ranges from a local `recording:` protocol addressed by history ID. It mixes
the two tracks on demand rather than creating another large audio file. No web server is needed.

## Not making things up

Small models answer questions instead of writing them down, translate, or add facts. Three layers
prevent that (`crates/bolo-core/src/guard.rs`):

- Transcripts are passed as data between tags, with worked examples, at temperature 0.
- In *fix* modes such as *Clean*, the model's answer is only a proposal
  (`crates/bolo-core/src/repair.rs`). It is lined up with the speech word by word. Punctuation,
  capitals, spelling, joined words, digits with the right value, and dropped fillers and repeats are
  accepted. Every other word is put back, because small models turn *dus tareekh* (the 10th) into
  *dusri tareekh* (the 2nd). Roman Urdu has no fixed spelling, so words are compared by consonants
  and endings: `waqt` equals `vakt`, but `gaya` is not `gayi`.
- *Rewrite* modes such as *Email* and *To English* may change the wording. Urdu number words become
  digits before the model sees them (`numbers.rs`), because small models translate *dhai lakh*
  (250,000) as 100,000. The result may not invent or lose a number, lose a "not", contain dates or
  addresses nobody said, copy from the prompt's examples, or switch the language where it should
  stay. If it does, the model is asked once more without the examples.

If a check fails, you get your exact words and a short explanation.

## Crates

| Crate | What it does |
|---|---|
| `bolo-core` | Settings, modes, vocabulary, prompts, the guard, language-model client, history (SQLite with full-text search), exports, model catalogue, downloads, network policy. No operating-system code. |
| `bolo-audio` | Microphone and system sound, resampling, decoding files, crash-safe recordings |
| `bolo-engine` | Loads the transcribe.cpp library at run time, cuts speech into pieces, worker protocol |
| `bolo-platform` | Everything that differs between systems, behind one trait (`Desktop`) |
| `bolo-runtime` | Puts it together: dictation, language service, file queue, meetings, setup |
| `bolo-app` | Windows, tray, commands for the pages in `ui/` |
| `bolo-cli` | Command line and smoke tests |

The interface in `ui/` is plain HTML, CSS and JavaScript without a build step. Serve the folder with
any static web server to work on it with sample data; see the first lines of
`ui/scripts/preview.js`.

## Platform adapters

| | Windows 10/11 | macOS (Apple Silicon) | Linux (X11) |
|---|---|---|---|
| Key to hold | any modifier, Caps Lock or function key | function key or combination | function key or combination |
| Insert text | clipboard + `SendInput`, or typing | clipboard + Cmd+V, or typing | clipboard + Ctrl+V, or typing |
| Clipboard restore | all formats | text | text |
| Selected text | UI Automation, then Ctrl+Insert | Cmd+C | Ctrl+C |
| System sound in meetings | WASAPI loopback | Core Audio tap (14.6+) | PulseAudio/PipeWire monitor |
| Speech and language engine | CPU, Vulkan | Metal | CPU, Vulkan |
| Network lock by the system | job object | no | no |
| Goes first on a busy graphics card, makes way on a full one | yes | no | no |
| Tested on a real desktop | yes | **no**, compiled only | **no**, compiled only |

## Choices worth explaining

- **transcribe.cpp instead of whisper.cpp or faster-whisper.** One 18 MB library runs Whisper,
  Parakeet, voice detection and speaker detection on any GPU. The CUDA build of whisper.cpp is
  735 MB, and faster-whisper needs Python.
- **A shorter window for Whisper.** Whisper always computes 30 seconds, even for three words.
  Dictation uses a 15-second window by changing eight bytes in the model's header
  (`crates/bolo-engine/src/gguf.rs`). That halves the wait at no loss for clean speech; see
  [BENCHMARKS.md](BENCHMARKS.md).
- **Cuts at pauses.** Whisper tends to stop at a long pause and leave out what follows. Pieces end at
  long pauses, and a file's transcript is checked against the voice detector: if the model stopped
  early, the rest is transcribed again.
- **Meetings in small steps.** Speakers are told apart first, so that a piece of speech ends where
  another person takes over and no line has the words of two people. The notes are written from eight
  turns at a time, in English; see [BENCHMARKS.md](BENCHMARKS.md#meeting-notes).
- **First in line on the graphics card.** While another program keeps the card busy, Windows shares
  it out, and a dictation took up to seven times longer. So Bolo asks Windows to do the live speech
  worker's work first, and the language model's while somebody waits for a sentence. Files, meetings
  and notes wait their turn. A card that also draws a screen is left alone, because everything on
  that screen would stutter. *Settings → Speech → Go first on the graphics card* turns it off.
- **A full graphics card.** When programs want more memory than a card has, Windows moves some of it
  to normal memory, and a model that lost its place is ten times slower. So the speech model loads
  first and is marked as important. The language model only goes to the card if there is room by
  Windows' own count, because the graphics driver also promises memory that others will not give up.
  Bolo keeps looking: if other programs fill the card later, the language model moves to the
  processor within seconds, and back when there is room.
- **Programs that run as administrator.** Windows hides every key from Bolo while one of them is in
  front, so holding the key would silently do nothing. Bolo notices such a program, says so once, and
  offers to restart itself as administrator.
- **The mini is drawn without a browser.** As a page, seven moving bars took half a processor core
  and kept a browser engine with 270 MB in memory all day. On Windows Bolo now calculates the picture
  itself (`crates/bolo-app/src/mini`), which takes 2 % of a core, in a window that exists only while
  there is something to see. Optional clear glass samples colours beside the mini. The main window and bar do not sample the screen.
- **A closed window is let go.** After a minute Bolo gives up its page and with it the browser engine.
  Opening it again takes about a second. The bar and the orb are pages too: whoever chooses one of
  them keeps the engine.
