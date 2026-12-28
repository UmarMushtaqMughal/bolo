# Measurements

Made while building Bolo, to choose models and defaults. Machine: Intel i7-11850H, 32 GB, NVIDIA
T1200 with 4 GB (a small laptop GPU), Windows 11. Small samples, so read them as a guide rather than
as a leaderboard.

## Whole dictation

From releasing the key to the text being in the app, 3.4 seconds of Roman Urdu, mode *Clean*:

| Step | Time |
|---|---|
| Speech recognition | about 0.9 to 1.0 s |
| Language model | about 0.2 to 0.4 s |
| Waiting for the clipboard and pasting | about 0.1 s |
| **Total (smoke test `dictation`)** | **1.3 s** |

When there is a pause before the key is released, the text is usually ready at once, because it was
transcribed during the pause. In *Raw* mode the language model is skipped.

Other times: window visible 0.7 to 0.9 s after the program starts; orb visible about 0.25 s after the
key goes down (0.16 s of that decides whether the key is held); microphone open in 50 to 90 ms.

## While another program keeps the graphics card busy

Two other programs computed on the T1200 at 100 %. *Going first* is the default on a card that draws
no screen.

| Step | Shared out by Windows | Going first |
|---|---|---|
| Speech recognition | 2.0 to 5.6 s | **0.8 s** |
| Language model, one sentence | 1.0 to 1.3 s | **0.4 to 0.7 s** |
| Whole dictation in the app | 1.7 to 5.5 s | **1.0 to 1.2 s** |

The same speech took 12 to 14 s on the busy processor.

It also matters who has the card's memory. Whole dictations in the app while other programs held
2.2 GB of the 4 GB, before and after Bolo learned to deal with that (see
[ARCHITECTURE.md](ARCHITECTURE.md)):

| Situation | Before | Now |
|---|---|---|
| First sentence after a start | 5 to 24 s | 2.8 s |
| The next ones, language model on the processor | 5 s | **1.3 s** |
| Two more programs claim 3 GB | 11 to 12 s | **1.2 to 1.5 s** |
| Room again, both models on the card | | 1.0 s |

The language model writes 59 tokens a second on the card when it goes first, 11 to 23 when the card
is shared out, 8 or fewer when the card is too full, and 22 on the busy processor.

## Length of the Whisper window

Whisper always computes a full window, however short the sentence. Roman Urdu Turbo (Q5_K_M) on the
T1200, which was also busy with another job. Error rates compare consonant skeletons, because Roman
Urdu has no fixed spelling and the references are in Urdu script.

| Window | 40 clean clips | 28 noisy clips | Time per clip |
|---|---|---|---|
| 30 s | 6.8 % | **6.1 %** | 3.2 s |
| 20 s | 6.1 % | not measured | 2.0 s |
| **15 s** (default for dictation) | **6.1 %** | 9.5 % | 1.5 s |
| 10 s | not measured | 10.5 % | 1.0 s |

So dictation uses 15 s, *Settings → Noisy room* uses 30 s, and files and meetings always use 30 s.
On the CPU alone a 30 s window took 14 to 18 s under load.

## Speech models

| Model | Roman Urdu | English (14 LibriSpeech clips) | Licence |
|---|---|---|---|
| Roman Urdu Turbo (default) | best: Pakistani spelling (`waqt`, `walid`), mixed speech | 9.4 to 9.7 % word errors | personal, non-commercial |
| Hinglish Apex | trained on Hindi: `vakt`, `vaale` | 6.7 % word errors | Apache 2.0 |

A recording of 84 seconds with Urdu, English and mixed speech was transcribed in 10 s.

## Language models

Twelve clean-up tasks in Roman Urdu, English and mixed text, including questions and commands that
must be written down rather than answered:

| Model (Q4_K_M) | Correct | Typical time on GPU | On CPU |
|---|---|---|---|
| **Qwen3.5 2B** (default) | 12 of 12 | about 1 s while the GPU was shared, 0.2 to 0.9 s when free | 2.1 s |
| Qwen3.5 0.8B | 9 of 12 | faster | |

A known weak spot of the 2B model is the Urdu word *parson* (the day after tomorrow, or before
yesterday).

## Meeting notes

Asked for the notes of a whole meeting at once, the 2B model gives tasks to the wrong person and
forgets others. It does much better with eight turns at a time, translated into English first, with
names instead of "I", and after one example. That is how Bolo asks. It still helps to read the notes
once: a task may appear twice in other words, and what was only talked about may be called a decision.

## Memory

With both models on the GPU:

| Process | RAM | GPU |
|---|---|---|
| App | 8 MB private | |
| Browser engine (7 processes), only with a window or the orb | 270 MB private | |
| Speech worker | 140 MB | 0.6 GB |
| Language server | 0.7 GB | 1.5 GB |

Without a GPU, expect about 0.9 GB for speech and 1.8 GB for the language model in RAM. Both can be
freed after some idle minutes (*Settings*).
